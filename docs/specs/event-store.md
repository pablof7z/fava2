# fava-event-store

The event cache: the contract every store implements (`fava-event-store`) and the one engine
fava2 ships (`fava-event-store-sqlite`). What happens to an event before and after it reaches the
store (verification, delivery to observers, watches) is in [fava-events](events.md). What an app
observes is in [fava-subscriptions](subscriptions.md). Which operations read the cache is in
[fava-scope](scope.md). The publishing queue's own store is in [fava-publications](publications.md).
Benchmarks and gates are in [Verification](verification.md).

## Requested

In time order. The user's words from the predecessor projects (NMP and the first fava, which
fava2 replaced) are included where they bear on fava2's store today. Adjacent demands made about
other areas are included where they constrain the store, with a note on how.

> fix 124 -- I don't know "collection-window" work is, but clearly ignoring limit is wrong

2026-07-12 18:38, Claude Code session `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`. About an NMP issue
in which local reads ignored a filter's `limit`. It applies here: store queries honour `limit`.

> wait, are you literally just working on fixing this one thing while keeping all the bad design instead of incorporating everything we should from nostrdb? like are you not even going to replace the horrible storage of events as fucking json instead of binary??!??!

2026-07-12 21:08, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`. About NMP's store,
which kept each event as a JSON string.

> implement everything we should to borrow all the good ideas and performance optimizations from nostrdb or anything else; the sky is the limit, no guardrails, seek performance and functionality, improve the database with no backwards compatibility needed -- measure things, use subagents for parallel work

2026-07-12 22:13, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`, as a `/goal` objective
for NMP's store.

> what about all the deep optimizations of nostrdb like the no copy buffers and binary encoding and 32 bytes vs 64 bytes and whatever else; I know there's a long list of optimizations that have been engineered over years

2026-07-13 06:54, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`, answering an agent's short
summary of NMP's planned database.

> room-query? wait, did you literally just worked on nip29 stuff? the database shouldn't have any nip29 awareness specifically; what have you been working on??

2026-07-13 07:14, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`. It applies here: the store
knows Nostr's general rules, not any one protocol's.

> during your evaluation, don't assume 1000 events... that's just because this has ingested almost nothing -- assume 1M events in the cache or some stuff like that

2026-07-13 07:45, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`, answering an agent that
measured store queries on a small corpus.

> no, a test to explicit ensure we are not able to read an old journal row is still a way of backwards compatibility, it's asserting not supporting an old approach, which is still encoding awareness of some old approach. Positive or negative awareness are both awareness. We should simply delete "legacy" bullshit.
> …

2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, answering an agent's
proposed rules, one of which was a test asserting old rows are unreadable.

> do you understand that there's no 3rd party consumers of ANY of this?!?? there is no need to preserve any old schema! no table names, nothing!

2026-07-28 22:58, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> nmp should OBVIOUSLY do that for mosaico on its own

2026-08-11 14:38, Codex session `019ff125-9f66-7151-9c1d-f8cba0a9b2f9`. An agent
had said that after a full disk broke NMP's database, the app (Mosaico) had to reopen the store
itself; the user answered that NMP should do it. Changed by the 2026-08-18 and 2026-08-19 entries
below, which reject storage-failure machinery.

> the encryption this is unnecessary; the database is in the user's device -- it's already trusted... -- wherever that "says no plaintext may
>      reach persistence." rule its at it's complete bullshit and needs to be corrected
> …

2026-08-12 18:05, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`.

> … when relayA sends us event 1, and its the first time we see event 1, we validate the event signature to ensure it's not forged *before* storing in the database and before relaying it to any part of the app that wants this event.
>
> when relayB sends us event 1 after we have already verified event 1's signature (because relayA already sent it or because it was already in our database somehow) we skip signature verification but we byte-for-byte check that the signature is what we expect.
> …

2026-08-12 18:11, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`. *Adjacent* (events): what
reaches the store has already been verified; verification itself is in [fava-events](events.md).

> send a subagent to review how nostrdb's codebase does this: "That re-parse cannot legitimately fail. It parsed once already on the way in. If it fails, our own cache handed back something we can no longer read." ==> because, afaik, nostrdb doesn't need reparsing -- it only parses json on the way in but the store is optimized for way faster queries than reparsing things --- I think.

2026-08-17 10:12, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> but parsing the json on the way out is a fairly expensive function, if we already parsed it I don't get why we need to store it as json; what's the point of that?

2026-08-17 15:12, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> "l JSON is signature re-verification" > idiotic; if the event is in the database we have already verified it's signature -- and even if we hadn't we can keep the signature already parsed anyway

2026-08-17 15:14, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> whatever the fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST -- THAT'S IT

2026-08-17 15:15, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> btw, what is it that you are actually working on? is the whole thing you're pursuing is the fucking space on disk the stupid database takes??? because if that's the case that's so far off from being a priority

2026-08-17 15:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> jesus fucking christ, write in some fucking internal fucking document about the fucking database the following:
>
> * events are fucking validated fucking once via schnorr when their event id is first seen coming from a relay and they need to be fed into the database
> * events in the db are KNOWN to have the right fucking signature
> * when a relay sends us an event for which we alrady have the fucking signature checked via schnorr we *can* do a string comparison to validate its good; if it's not good we know the relay is evil and can do something about it
> * events going out from the database MUST NOT BE FUCKING VALIDATED

2026-08-17 15:29, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. Sent again a minute
later with "/whiteboard to ensure this is the case properly" added.

> about persistence_fault => tbh, you are spending so much time, and so much machinery, around designing when there's a write issue in the database -- to be honest, I don't care about any of this -- if the design, any design, can be simplified by loosening these "write" guarantees, that would be VERY GOOD. /simplify

2026-08-18 20:16, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> this is 100% not needed. 100%. Complete deletion. Any type of "persistence error" is completely fine to just lose the data.

2026-08-18 20:29, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> … no, restoring from the database is not important AT ALL. there is no important data to protect, if a database fails who cares. Seriously, the amount of machinery built around all this absurd "database failure" thing is insane. Something totally overfitted. All this should be far /simplify

2026-08-18 20:33, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, answering an agent
that said the store's crash-restart recovery had become the only recovery path. This changes the
2026-08-11 request that NMP reopen a broken store itself.

> no, the offline-first part *is* needed, stuff like that *is* important, what we dont need to obsess over is this "faulty disk protection" and shit like that

2026-08-18 20:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Adjacent*
(publications): offline-first publishing stays; disk-fault protection does not.

> delete a post => delete from the feed instantly.
>
> and no, it doesn't cost a bunch of fucking checks -- you mark it as deleted in the events database right away, you find active live queries that would match the deleted event and tell them to remove that event from their live query.

2026-08-18 21:06, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> … there is no data to be loss! there are no consumers of this! I told you, the database is just a fucking cache for the most part.., thats why fault tolerance is not important!

2026-08-19 05:49, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, answering an agent's
claim that a change "prevented user data loss".

> REQ-evt-006: Leave up to the apps; but when we ingest a kind:5 (or when we publish one from the app itself), the ingestion of the kind:5 that deletes events (assuming they are deleted by the same owner, i.e. pubkey1 can’t delete pubkey2’s event), the kind:5 event is ingested and the deleted event is marked as deleted (such that the same event is not refetched and resucitated later)
>
> req-evt-008: when a replaceable event is [replaced] the [replaced] one must be immediately dropped. Auto-cancel.
> …

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`, ruling on an agent's
candidate requirements.

> good answer. Yes.
> …

2026-08-19 20:35, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. The user had asked whether NMP's
storage needs any particular design or technology. An agent answered that no engine, SQL or
key-value choice or schema is required, but "a real embedded ACID store with transactions and
crash durability" is, one that is embedded (no server process) and cross-platform, with atomic,
crash-safe acceptance and "accepted is a durable fact". The user agreed. The atomicity and
crash-safety parts hold for fava2's store. Durability is changed by the 2026-09-11 13:40 entry
below: it is up to each store, and losing recent saves does not matter.

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless -- there's literally nothing to be migrated so what's the point of testing how they perform under seeing a schema that will never be seen? those tests and, if there is any, the code that ensures that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`, about a store's
schema checks in the first fava.

> … Keep it (Recommended) …

2026-08-30 17:58, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. An agent asked
whether to keep a store's schema check and its test ("A stale dev store from the previous build
refuses to open with a named error rather than partially deserializing into wrong state") or
delete both; the user selected the agent's option label quoted above, keeping them. This changes
the 17:54 message for that check. Whether the user's 2026-09-06 13:16 goal (below) withdraws it is not
settled ([Verification](verification.md) A16).

> … 4. there should be no schemas.... just flatten it all to 1, this is stupid, there is no need to do schemas until things start getting built on this shit!
> …

2026-09-01 14:24, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, answering an agent's
question on a store's schema version.

> … I said no more schema versions -- it's all version 1 until any of this crap is usable! very far from it

2026-09-01 14:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, answering an agent
that proposed a schema version bump with a read path for the old shape.

> absolute bias towards validating what is strictly necessary.
>
> validating if an event has the right nostr signature is important for the protocol.
> validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them
> …

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Adjacent*
(product): the store keeps an event with broken tags as it arrived.

> … * Fava::at(path) -- doesn't that imply a single type of cache/eventstorage/etc? …

2026-09-03 08:50, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, reviewing an agent's
API draft.

> don't mention redb anywhere; the rust code should be more rust pseudocode -- it's borrowing from current fava words and decisions way too closely
>
> 1. more like
>
> let fava = Fava::new()
>    .cache(FavaSomeCacheAdapter())
>    .someOtherStorageConcern(FavaSomeOtherStorageAdapter()) …

2026-09-03 09:13, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The code is
illustrative: the cache is something an app plugs in.

> more large things we are missing in the pad -- each of these demands it's own careful investigation and consideration via deep reasoning subagents
> …
> event-cache.md
>
> some things to tackle:
> * efficient event indexing (how do we index at the event cache to be able to serve a REQ "#t": ['nostr']?
> …

2026-09-03 21:22, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> I dont think we need that

2026-09-04 05:26, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. An agent proposed reading
either the current version of a replaceable event or every version fava still stores, replaced
ones included; the user declined the stored older versions.

> for the mvp, let's not start the event cache with something like redb; let's start it with a database adapter that's more flexible, like either a nosql or sqlite

2026-09-04 09:11, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> 1

2026-09-04 09:25, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. An agent asked the user to
choose: "keep MVP Events volatile behind an adapter" or "make MVP Events persistent now,
preferably with SQLite"; the user chose the first. This changes the 09:11 message for the MVP:
the SQLite start is deferred. Changed again on 2026-09-11 12:08 below (a SQLite store).

> no adapter needed for publishing queue storage; the lack of providing a storage adapter for events means no events can be stored

2026-09-04 09:26, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, on the same question. Changed
on 2026-09-14 15:18 below: a store is required.

> this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`, as a `/goal` objective.
It forbids code that "allows for ANY type of compatibility" and does not name the schema check;
a check that refuses an old store allows no compatibility, so whether it withdraws the 2026-08-30
17:58 choice to keep that check is not settled.

> … let fava = Fava::new(......)
> …
>  .storage({
>     event_cache: Storage::EventCache::Sqlite.new('./db.sqlite'),
>  }) …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, in a sketch of how an app
initializes fava. Illustrative, not settled syntax.

> … 2. I think I prefer .routers([ router1, router2... ]).stores({ event_cache: ...., unpublished_queue: .... })
>
> 3. I don't know if it's idiomatic to organize crates this way, but wouldn't it be nicer to have crates/routers/outbox/ which defines Fava::Routers::Outbox.new(), for example? or crates/stores/event-cache-sqlite which defines Fava::Store::EventCacheSqlite.new()
> …
> IMPORTANT: these are just wild ideas, and perhaps completely NON rust idiomatic, so don't try to humor me at the expense of creating something that feels unnatural, or that will have bad architectural consequences down the line in anyway or bad performance implications or anythig like that. …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Items 2 and 3 are settled
by the next entry; their syntax stays illustrative ("just wild ideas").

> … 2/3. Perfect. We're in convergenace on that point. Mark this part as settled in a file of … so we track the things we've agreed on. …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The agent had answered "yes
to `.routers(...)` and `.stores(...)`. nested directories are fine". The user settled items 2 and
3: the stores (event cache and unpublished queue) are passed as calls when fava is built, and
crate folders are grouped by purpose, such as `crates/stores/event-cache-sqlite`. Master meets
neither ([Requested, not met by master](#requested-not-met-by-master); [fava](fava.md)).

> … scoped({ with_cache: true, with_relays: LastChecked(3600), relays: [1,2], exclusively: true }).query({ kinds:[0], authors:[pubkey1]) -> "load from cache, but only from events that we know came from relay 1 or 2, and actually hit relays from that list if we haven't checked them for this in the past hour"
> …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (scope): reading
the cache restricted to what named relays sent needs the store to know where each event came
from. The recent-check part is fava-subscriptions' ([fava-subscriptions](subscriptions.md#reusing-recent-relay-checks)).

> … before I forget to mention an aside we need to capture:
>
> * publish queue's store adapter should also serve as a cache, i.e. if I publish a kind:1 while offline and I have an active subscription, my unpublish kind:1 shouldn't be in the event cache because it might not even be signed yet (remote signer for example), but it should be in the unpublished store so that the store can also provide matching events for a subscription

2026-09-07 09:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (publications):
the event cache holds signed events only.

> … 4. we don't need to overengineer this, but, if it's easy to implement, we could say that if an event will be published to relay 1 and the query could include results from that relay, the unpublished/unsigned event should be shown (i.e. publish to r1, query is NOT explicitly events form r2). If the query is no cached items then the event doesn't match (i.e. the publish queue store is a store after all) -- perhaps the name shouldn't be scoped({ use_cache: bool }), maybe it should be `from_stores: bool` …

2026-09-07 10:09, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (scope,
publications). The name is an idea, not settled.

> ok, but redb event acceptance performance is irrespective of api shape and all that; that's a performance botleneck that needs to be assessed independently of the architecture, isn't it?

2026-09-07 14:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, answering an agent that
measured 10–22 ms per event acceptance in the old store.

> … The rebuild the whole db per accepted event is obviously completely unacceptable and must be properly designed.
> …

2026-09-11 12:06, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> Also, send an opus agent to design and sonnet agent to build a competing event cache store so that e ensure the event store is not coupled to the current implementation. Make an SQLite adapter for event store that competes with Redb.

2026-09-11 12:08, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> There are two separate things that need to be optimized:
>
> The event cache adapters (redb, SQLite)
> The event ingester that matches incoming events with active observers
>
> These need to be separate things.
>
> fava-events is the thing (i think) that matches incoming events from relays with active observers.
>
> things like fava-event-cache-{redb,sqlite} need to be optimized on storage, query running, indexes, etc. indexes for event cache stores should support the valid nip-01 filters such that it can search over the cache based on any filter like ids, #\<single-letter-tag>, authors, since, until, etc
>
> This needs PROPER SUPPORT at the store level, not a hack. /opsx:propose

2026-09-11 12:21, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> That event store api looms pretty shitty, it needs to be rethought

2026-09-11 12:26, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent
that described the store boundary then on master: stores never saw a query, the old store reached into
fava-events' internals, one event per commit.

> Watch doesn’t belong in the store; it belongs in fava-events
>
> Expire shouldn’t be something an outside caller calls; the store should apply expiring events
>
> The ingester shouldn’t be coupled to event store.
>
> Events come from relays, they are sent to fava-event which multiplexes the event to interested observers, and sends it to the event cache.

2026-09-11 13:38, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
eight design questions for the store. The order "multiplexes … and sends it to the event cache"
is changed on 2026-09-14 11:05 below.

> Keep count.
> 2. Yes, replace whatever policy
> 4. Up to each store. And no, don’t for redb nor sqlite. It’s a cache, if it loses things it’s completely irrelevant

2026-09-11 13:40, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent had asked:
keep `count`, which had no caller (it recommended dropping it); (2) replace the "settled" expiry
policy and change log with expiry applied by the store; (4) flush to disk on every commit (it
recommended yes). The user kept `count`, agreed to replace the policies, and left durability to
each store, with no flush on every commit for the old store or SQLite.

Superseded on 2026-10-22: the user had counting deleted from the product (see the requirements ledger); the store keeps no `count`.

> I had talked to you many times about the concept of using fava.scoped(…) as a way to set stuff like
>
> Cache use true/false
> Hit relays bool
> Which relays to read/write
> Exclusively get results from those relays or any
> Account to be used (in case relays are/might need AUTH, or for publishing
>
> I think the store should use this same scope, as well as fava-events, fava-publish

2026-09-11 14:10, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (scope).

> Request::from shouldn’t be kept because of a fucking test! /cohesive ! /simplify
>
> No req_as. The use of the account is just in case a relay demands auth so we may auth with that account
>
> 2. “Under its lock”? What lock? Giving events to the cache store should come after sending it to matching active subscriptions. As a fire and forget.
>
> Fava-events-store would probably just be a types thing but no implementation/runtime right? Just defines what an event store implementation crate provides?
>
> SQLite version whatever is the latest one I don’t know
>
> 7 just fucking sign a million events using fava with different real payloads or get some real events sample from damus and primal relays…
>
> 9. Yes
>
> 10 no. Also, ephemeral events should never be written to the cache. One ray REQ serves several subscriptions but it’s not the event cache the one that multiplexes to active observers like I said a million times! It’s fava-events the one that matches and delivers to active subscribers. Event cache is completely separate responsibility!!!

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
sixteen questions. Among them: (2) should `fava-events` hand each batch to the cache first, under
its lock; (5) a `fava-event-store` crate for the store interface, shared rules and planner; (6)
SQLite 3.37.0 for now; (7) a real relay dump of about 1M events for benchmarks; (9) events read
over AUTH as one account are visible to every account's scopes; (10) `cache: false` affects reads
only, and every event is still written to the cache, because "One relay REQ serves several
scopes, so 'don't store' can't be per scope". The user answered: delivery first, then the
cache, fire and forget (changed on 2026-09-14 11:05 below); the store crate holds types only; the
latest SQLite; benchmark data signed by fava or sampled from Damus and Primal (*adjacent*,
verification); yes to 9; no to 10, and ephemeral events are never written to the cache. The
2026-10-12 correction below replaces reading item 10 as a scope-controlled write exclusion.

> 1. Y
> 2 yes, if a relay issues some authentication requirement because of a req the auth policy is enacted (with the account on the scope as the one the auth policy receives)
> 3 y
> 4 y
> 5 y
> 6 no
> 7 y
> 8 caches that can support it should allow starting the subscription with results sync; up to the cache (send a sonnet subagent to see how ndk’s NDK.subscribe() supports bringing in results synchronously as well as emitting them async afterwards depending on cache adapter)

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
eight questions. Two bear on the store: (6) "Replacements and deletions always reach the cache,
even with cache off?", answered no; (8) "New subscriptions start empty and their cached matches
arrive a moment later?", answered that a cache that can should let a subscription start with its
results in hand. The others belong to [fava-scope](scope.md) and
[Authentication](authentication.md).

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it
> …

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent
that proposed dropping `count()` because no app used it.

Superseded on 2026-10-22, when the user said “complete delete the event counting `count` code from everywhere, like fava, fava-events, etc etc shouldn't support .count({ some filter ... }) -- I don't want to have support for that yet, so delete from docs, specs, readme, structs, code, etc etc etc”. `count` is no longer required.

> … Adopt side-thread design …

2026-09-14 11:05, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent asked
whether to keep the planned design (deliver first, cache fire and forget, rules in stores) or
adopt a "side-thread" design: a "dumb store (query + save, read-your-writes), store-before-notify,
`fava-events` owns Nostr rules via queries under one check+save lock". The user selected the
agent's option label quoted above. This changes the 2026-09-11 order (deliver, then cache): the store is saved
before observers are told. Where the rules live and the lock are changed again by the entries
below.

> … Isn’t it fucking obvious that this fucking belongs on the event store individual implementation???? Why on earth would fava-events absorbe responsibility of WHAT the fucking store needs to do to update the event source????! Why???! It’s SO obviously a COMPLETE violation of boundaries! I don’t understand how you can think this belongs in fava-events.
> …

2026-09-14 12:42, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, answering an agent's
plan in which `fava-events` looked a copy up by id and wrote only to add its relay as a source.

> Yes. We can demand from event cache a best-effort (meaning, doesn’t need to be perfectly accurate, no false-negatives, can have false-positives) O(1) has_event_id(id) function. A simple LRU at each event cache store gating that would get 99% of the performance benefits.

2026-09-14 12:50, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> Jesus Christ you’re so stupid. The has event id function would return null or something when false/true is unknown. Ffs. If needed the function could accept a “force check” to check the actual db to get a final decision. Or even without that a simpler, when unknown it fucking checks the fucking database for that fucking id. Even if its not o(1) on those rare fucking checks you piece of shit

2026-09-14 12:55, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, answering an agent
that proposed `has_event_id` answer `false` for "definitely not stored" and `true` for "maybe".
This refines the 12:50 message: an unknown id is checked against the database.

> What lock? Why is a lock necessary at all? Are you fucking kidding me???
>
> “Take the lock. Ask again. Hand the copy…” what on fucking earth is wrong with you????
>
> Even verify the ID is retardedly wrong; only verify the event and signature if it’s going to be ingested because it’s a new fucking event!!! …

2026-09-14 13:16, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. This changes the
11:05 choice of a lock in `fava-events`. *Adjacent* (events): verification is for new events.

> It obviously belongs to the store implementation to reject an older event on same coordinate during the store.put(event)
>
> ALL these questions are absolutely obvious. You just keep overthinking things because you are lazy

2026-09-14 13:36, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, answering an agent
that asked how two versions of one replaceable event arriving at once should be handled (converge
after writing, or serialize new-event decisions). This changes the 11:05 choice of `fava-events`
owning the Nostr rules: the store applies them when it saves.

> can you, for the love of fucking god stop overcomplcating things???!?! why on earth would … save FORCE implemetnations to return a result of what happened, return a commit number, why? DO LESS. BE LESS FUCKING MIDWID-CLEVER-- WHY ARE YOU ADDING ALL THIS SHIT I NEVER ASKED FOR!?!?!??!??!?!?!?!?!

2026-09-14 13:53, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, answering an agent's
plan in which `save` reported per event whether it was saved, already held, not held,
replaced, deleted, expired or ephemeral, plus the removed ids and a commit number.

> sure, whatever

2026-09-14 14:22, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent asked
whether `save` should return `Changes { kept, removed }`, with watches applying only what it
lists; the user agreed without interest. Questioned by the next two entries.

> no, the only valid architecture is
>
> app says smoething like fava.subscribe(\<filter>)
>
> for the event filling part (i.e. not for the "use these relays in this way, execute these filters in this way, etc ,etc"), that subscription is registered into fava-events to get the backfill of whatever fucking matches the filter on the event store and then registers the observer shit

2026-09-14 14:25, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, answering an agent that
defended a second relay fan-out path for consumers without a store. *Adjacent* (events,
subscriptions): the store answers the backfill query.

> it MUST be removed openspec-propose -- a store is required

2026-09-14 15:18, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, on the same fan-out path.
This changes the 2026-09-04 09:26 message ("the lack of providing a storage adapter for events
means no events can be stored"): fava-events always has a store.

> why does save() need to return `kept`?

2026-09-14 15:28, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> I'm still not following....
>
> app does app.subscribe(\<filter>)
>
> the observer is registered on fava-events with the filter and backfilled with whatever matches from the cache.
> …
> Without knowing anything about the store, fava-events can know, at the time of receiving each event:
> …

2026-09-14 15:43, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent* (events):
the rest of the message is the user's worked example of `fava-events` updating observers without asking
the store what a save did.

> I don't know if we need to keep the event in memory on fava-events, I thought that you said that was the case to avoid two subscribers of the same event from having to duplicate the memory to hold both events; my simplified version also works without holding the event; simply whenever there's a replaceable event coming in we check in an LRU "what's the currently known best version of coordinate X" if what comes in is worse we ignore, if its better we update the LRU and proceed (i.e. send to the store + subscribers), if we don't know we ask the store what's the created_at of that coordinate.
>
> 1. I made a mistake on kind 9<>5... fucking obviously....
>
> 2. whatever, I don't care. if it comes to it fava event store's put can emit a signal so that we know when an event that has already been deleted was attempted to be stored, so we can send a signal to all subscribers "event id is actually dweleted" -- doesn't matter much really

2026-09-14 15:55, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The agent had
agreed that `save` returns nothing in this model, and asked (2) what to do when a deleted note
that no open observer saw deleted is resent. Item 2 is an idea, not settled: the store could
signal a refused, already-deleted event.

> go ahead

2026-09-14 16:10, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent summarized
a plan (the store API as `has_event_id`, `save`, `query` and `count`; the store owning
representation, indexes and rules) and ended "Next step: rewrite the pad to match the plan as a
new revision". The user's "go ahead" let it rewrite the pad; it is not the user's agreement to the
plan's contents.

> remove

2026-09-14 16:24, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. About two reading
methods of `fava-events`; see [fava-events](events.md).

> why does fava-relays need to query the store???

2026-09-14 16:38, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> a req stores what the relay sends??? no... that's totally wrong... a REQ should send whatever fucking came in the wire so that fava-events processes it in whatever way it sees fit

2026-09-14 18:47, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (relays): relays
neither read nor write the store.

> the redb store should be deleted instead of updated -- completely remove it, same for memory store

2026-09-14 20:01, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, while an agent was updating
the old and memory stores to the new contract.

> I mean, sqlite only for now, once things prove to work we'll reintroduce other store engines, I just don't want to keep a bunch of implementations up to date for now

2026-09-14 20:04, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. This changes the 2026-09-11
12:08 request for a SQLite store competing with the old store: SQLite is the only engine for now.

> … fava-event-store-sqlite shouldn't be called anywhere "the only engine" it's just "SQLite event cache store"

2026-09-15 07:26, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> … 1.
>
> fava.query/count having the "restricted to sources" -- isn't that what .scoped() is for? that sounds like a different way of expressing the same thing which is something we explicitly dont want
> …

2026-09-15 07:36, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (scope): an app
restricts reads by source through the scope, not through a second parameter on `fava.query` or
`fava.count`.

> json parsing, signature verification, id verification, all that stuff is costly -- I want to understand when and how we are gating these expensive operations. Keep answers to the point in bullet point form until I ask for more details. Don't only investigate these specific questions, use them as starting point to investigate more throughly
>
> * are events in sqlite stored in json (hence we need to reparse them on read)?
> * do we need to parse the entire json event when it comes from the relay to get its id or is there room for optimizations (I believe nostrdb project does something to improve this?)
> * do we refer to ids/pubkeys as bytes or as strings? should we use them in byte form to save on memory?
> * does sqlite cache store ids/pubkeys as bytes or strings?
> * do we properly gate when we do sig verification so we don't sig verify unnnecessarily?
> * do we properly gate event id so we don't cerify it unnecessarily?

2026-09-15 09:30, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. Questions, recorded because
they carry the concern; the answer about stored JSON is in the Assumptions.

> … fava relay should just send the event to fava-events directly and fava-events is the one that sends it to the event cache store -- I think this could all be simplified too but the part identified on problem 1, regardless of this other stuff, makes sense, we shouldn't be json-decoding the same thing twice …

2026-09-15 12:46, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. *Adjacent* (relays, events):
only `fava-events` hands events to the store.

> completely remove from everything anything related to nip-50 search; it's too early to support that
> …

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. It applies here: store
queries have no full-text search.

> … sources.exclusive_relays = from what relays to accept events from or to publish to
> sources.relays = from what relays to add a demand/publish to
> sources.cache = query the cache?
> sources.routing = use the router to add relays? (equivalent to what we've called in the past "auto" routing vs "explicit" routing)
> …

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`, proposing the scope's
shape. *Adjacent* (scope): `sources.cache` is described as whether to query the cache, and
`exclusive_relays` restricts which relays' events are accepted.

> the event verification when cache is false.... jesus christ, that's such a mundane detail, but sure, yes, it can check the cache to see if the event was already validated, but ffs, this is such an irrelevant detail...

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-events](events.md) and
[fava-scope](scope.md) carry the same message). At the initial input edge, `cache: false` may still
permit consulting prior validation for an external signed-duplicate signature-byte comparison.
Neither the lookup nor an id result is mandatory or sufficient evidence; fava-events itself makes no
validation decision.

> that's wrong, publications cache:off means nothing, cache:off just means "don't read from the cache" -- if an event is correctly published to a relay, even with cache:off in the scope, the event should be added to the cache.
>
> in that example both an observer and the cache should have version 3 (once the event is published to a relay).

2026-10-12, current conversation. This replaces the old cache-off write exclusion: the scope
controls cache reads only; a successful relay publication caches its full event.

> 1. is RelayFact really needed? the intended bool is kinda redundant; if it's in the EventRecord as a relay and has a observed_at of null, then obviously that means it is inteded to be published, isn't it?
> 2. this `Report` thing is kind of a clusterfuck imo:
> * Intended -> not needed, just call passing the event, the relay and observed_at: null, when it is accepted call again with observed_at: now()
> * Observed -> why? the publisher does have the event, so it doesn't need to just send the id, otherwise, for example, if this is the first time the event is stored by the cache and all we're giving it is the id then the event cache won't have the event to keep it even though it knows the event is in some relay and that the event should be stored! absurd!

2026-10-12, current conversation. The full event accompanies a relay observation so the cache can
store it even when it held no prior event; id-only updates do not satisfy this.

> whether a relay eose's before the cache serves the event it had it doesn't matter, an event comes in from some source, most likely the cache since it would be way faster, if the relay sends a different event with a higher created_at on the same coordinate then a replaced event is issued to the observer. This is pretty obvious; there is no "composed read finish" -- events are just streamed into the observer as they arrive.

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-subscriptions](subscriptions.md)
carries the same message). Names the cache as an example of a source that may answer first, not a
measured speed guarantee. A newer relay event produces the ordinary coordinate-replacement
observation; this does not give the store ownership of observer transitions or add a composed
read-finish gate.

> Stuff like "cache's sae takes VerifiedEvent so an unsigned body cannot be stored"... this is enforcing business logic at the type-level; just let the cache decide its own business logic instead of, in a roundabout-way, coupling business logic that's local to the cache, within the type. It's the cache's role to decide what qualifies as an event it should cache. For example the event cache should also not store ephemeral events; does that mean that you will want to make the type instead of VerifiedEvent make it VerifiedEventThatIsNotEphemeral? No, that would be ridiculous.

2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-events](events.md) has
the rest of the same message). What the cache will and will not store is the cache's own plain
rule, the same way ephemeral events are already excluded with no type enforcing it; an unsigned
event is not to be excluded by a type refusing to hold one.

> fava-event-store EventStore says that it needs to implement count() -- is that actual runtime code
> that fava-event-store implements? or is it code that each adapter implements? the count() code
> should be a concern of the individual adapters

2026-10-10, current conversation. `count` remains a store capability, but its runtime work belongs
to each adapter. This does not decide a shared trait signature or an adapter algorithm. Superseded on 2026-10-22: the user had counting deleted; the store has no `count`.

> so fava-events grew an entire "Feed" concept and supporting machinery which only purpose is for
> the event cache store to read and see what it needs to store? that sounds pretty stupid

> ok, how do you propose this works then now? did ypu update the pad?

2026-10-10, current conversation; exact UTC time and session attribution unavailable. The
first question rejects treating a Feed built only for cache writes as settled. The second asks for
a replacement proposal and whether the Pad was updated; neither approves a channel, API signature
or replacement mechanism (A28).

> no errors surface anywhere on queries, observer, etc, nothing like that; only whatever mechanism exists to stats and status of the cache surface errors; but queries and stuff like that just returns empty when there are errors on the event cache
>
> KISS

Current conversation; exact timestamp/session provenance is unavailable. The user answered the earlier
question of what happens when cache IO fails. The cache may expose those failures through its own
stats/status, but no query, source or observer error path follows from them.

> it might be useful to have a events cache adapter that's in memory just for testing stuff mostly? with like keeping events in a configurable LRU? thoughts?

2026-10-09, current Codex conversation; exact UTC time and session attribution unavailable.

> no, it only has an LRU, stop expanding the fucking scope! KISSS!

2026-10-09, current Codex conversation; exact UTC time and session attribution unavailable.
This correction limits the proposed in-memory adapter to its LRU and replaces the temporary
2026-09-14 SQLite-only direction for that adapter. It does not change SQLite's own retention.

> … my question is: $wtf does add_source even exist? the event cache and publications as sources of events are known... so why have it as this runtime thing that's added at any random time? this seems unnecessary flexibility

2026-10-16 12:10, Codex session `01a1449d-0b92-7c62-99df-2a257ea22b1c`. The user challenged
runtime source registration as unnecessary flexibility; the current adopted removal plan below
settles the bounded implementation.

> and what on fucking earth is "AttachedIndex" what the hell is all this garbage??!?!

2026-10-16 12:10, Codex session `01a1449d-0b92-7c62-99df-2a257ea22b1c`. The user challenged
the arbitrary attached-index example.

> Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-17, current conversation. The user authorized the supplied "Remove separate ephemeral-event
handling" plan. It places ephemeral write eligibility in the shared store runtime and preserves
reads and all retirements; it does not change physical storage adapters.

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-17, current conversation. The user adopted the supplied "Remove runtime event-source
registration" plan. It removes arbitrary runtime source attachment while preserving the optional
constructor cache, ordinary incoming records and existing selection behavior. This records the
current authorization rather than attributing the agent's plan text to the earlier user.

### Peeking at the total of events

> things I thing we should be able to peek
>
> * total events in event store
> * total connections and subscriptions
> * total known relays
>
> we don't need live values if it's hard or has perfromance implications

2026-11-02. The first bullet is this crate's. Of an agent's proposal for it, in the same message:
"fava-event-store getting an "unflushed" assumes all event stores would have such a "flushing"
concept; that's specific to the sqlite one". The other two bullets are
[relays](relays.md#peeking-at-connections-subscriptions-and-known-relays) and
[fava](fava.md#peeking-at-totals); A52 is the design.

### Requested, not met by master

The user decided these; master does not do them.

- Stores and routers are passed as calls when fava is built, and crate folders are grouped by
  purpose (2026-09-07 08:34, settled 08:58). Firm on the shape; the syntax is illustrative.
  Master takes a prebuilt `FavaEvents` built from a store, and keeps crates flat under `crates/`
  ([fava](fava.md#requested-not-met-by-master)).

### Event-flow decisions

> … weather reads may bypass reading from the event store -> we can remove that, but we must have a way of saying that querying the relay for live data must be done, for example an app might say "give me alice's **current** kind:0" which must query the relay regardless of whether we already have alice's kind:0 in the cache …

2026-10-17 10:53 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Removes
the store-read bypass while keeping explicitly requested relay work independent of cached matches.
Superseded for reads on 2026-11-02: a subscription can `skip_cache()` ([fava-scope](scope.md) A28).

> … It's the responsibility of the event cache to provide what it has been given, regardless of when/how often it writes to disk -- we want to avoid duplicating a "what events do you have that match this filter" in both the event cache implementation and also in fava-events; … The event cache implementation doesn't need to be bulletproof from the start, i.e. if we miss an event here and there because of a small race condition, that's completely ok, what we don't want is to have a lot of machinery added, and leaked outside of the event cache, just to try to avoid it. KISS. …

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The cache owns read-visible received records and
storage timing; fava-events must not maintain another large filter engine to bridge disk writes.

> Require backend + LRU (Recommended)

2026-10-17 12:48 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`, user answer to an agent's question: "Should this
implementation require an event-cache backend and include the configurable in-memory LRU adapter
we discussed?" Chooses the required backend and one configurable memory LRU adapter; it does not
select an eviction algorithm, constructor spelling or additional retention policy.

> the event cache should never ever ever store ANY ephemeral events, there's no need at all to
> have any code other nooping when it receives a "save this event to the cache" (i.e. check if
> it's ephemeral, if it is, skip it)
>
> remove the unused time machinery

2026-10-19, current conversation. Sharpens the 2026-10-17 "Remove separate ephemeral-event
handling" plan above: master had instead given `SqliteStoreBackend` its own in-memory map that
kept an ephemeral record queryable for the life of the process, which the plan's own words
("excludes … writes … before enqueueing") never called for. No backend may retain or answer a
read for an ephemeral record; the one check lives in `EventStore::write`, where records are
handed to the cache, and no backend needs ephemeral-specific code of its own (A35). The second
line removes `Clock`/`SystemClock`/`ManualClock` from `fava-event-model`: no store or
`fava-events` ever took one as a parameter (A10, A25; [fava-events](events.md) A23, A29, A30).

> … the cache should remain mostly responsible for read/write/load/save.
>
> … for replaceable events -> what's the best known version of this coordinate (the event cache adapter might keep an LRU to make these checks fast and synchronous)
> * for delete events -> retrieve the tagged events from the cache, if found, determine and apply deletions, the event cache is told "mark event id x" deleted (i.e. the event cache doesn't re-apply deletion logic based on an incoming deletion event; it's told "event x is now deleted"), …
>
> … this lru thing is just one idea, maybe not a good one, but we need to do this kind of check of "has this event been deleted?" in a careful way since we need to apply this to every incoming event, 99.9999999% of events are not deleted, and we need to be pragmatic in this check; it would be totally acceptable for example, for a deleted event that we've seen its deletion befoe we've seen what was deleted, to even show up in an observation momentarily, it wouldn't be ideal, but what I'm saying is that optimizing for not adding crazy performance implications or lag to apps is more critical than a false negative every once in a while.

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. *Adjacent* (fava-events): explores targeted cache lookups and resolved deletion writes
instead of the broad per-event `EventFacts` exchange. The complete message and arrival-order
examples are in the ledger's fava-events entry. The proposed LRU and shortened keys are not decisions.

> the other thing I was thinking is that we shouldn't check "does the event cache have this event"; we should just tell the event cache "this event exists" and when it comes from different relays it doesn't matter, and maybe the event cache can keep like some kind of high performance thing where it keeps track of all relays it's ever seen and gives them some sequential number or something and we just add on the event cache "event id x has been seen on relay x" or something like that, but fava-events shouldn't need to know apriori "in which elays has this event been seen?" before sending it to the event cache, it just always sends it to the cache and the cache might track it in some table or something

2026-10-19, same session, next message. The cache records events and event–relay associations without
requiring fava-events to load prior relay history. Relay numbering and table layout remain ideas.

> … a false negative is preferrable to that performance impact you are describing; so the question is what optimizations do we put in place to make that as fast as possible; some of the things I've described earlier like the deleted keys, the lru of coordinates for best-known replaceable events, all that is stuff I'm proposing to make this optimized, but what I want from you is to riff on them, explore, propose, think, research, etc etc and give me your proposals of how to make this pragmatically optimized

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. *Adjacent* (fava-events): clarifies the optimization priority and requests exploration,
without selecting a cache mechanism (A38). [fava-events](events.md) quotes the complete message.

> right, where we saw the event is added in a different table, right? good, the event doesn't need to "update its timestamp", not sure why that would be the case we say "event id X arrived" -- the timestamp (created_at) doesn't change; the event id hashes it.
>
> about the batches; sure, sqlite recommends grouping writes... that sounds good, but that 100% sounds like something the specific sqlite cache adapter cares about; fava-events shouldn't be designed because ONE specific adapter's database engine prefers batches... not that fava-events shouldn't work in chunks/batches, but the reasoning to make fava-events work that way can't be because sqlite prefers that.
>
> about removing the other scans; not sure what those are about: ""- Targeted cache lookups currently walk pending writes"? wdym? "- Affected observations reseed their results" -- why?
>
> * also, the sqlite adapter should probably not store the event as a json thing that needs to be decoded after the fact, right? it should be decoded once and stored as such?

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. An agent had described separate event and event–relay rows. Event–relay associations do not alter
`created_at`; fava-event-store-sqlite owns write batching and cannot set fava-events' processing shape.
The user asks for explanations of the agent's scan/reseeding claims and proposes avoiding repeated
JSON decoding. No schema, decoded representation or processing mechanism is selected here.

> "the time it was observed on a relay" would not go on the events table; it would go on the table that keeps events<>relays, right?
>
> … "Seeing unsaved updates is necessary. Searching the queue isn’t. The cache should index pending state by event ID and coordinate" => Agreed
>
> … "and sightings separately" -> yes, different table, but for the love of god don't call it "sightings" -- sounds like its from X-Files.

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. The user agrees to pending indexes by event ID and coordinate. Relay observation
time belongs only to the event–relay association table, separate from the event's immutable
`created_at`. The association is not a new domain concept; table names and representation are
not settled here. [fava-events](events.md) quotes the adjacent processing-owner correction.

> update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Authorizes target documentation, not Rust implementation.

> stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

2026-10-20, current Codex conversation; exact UTC time and session identifier unavailable.
The cache supplies matching ordinary records; fava-events combines event meaning. The user then
authorized the narrowed plan with “Implement the plan.” A41 records its concrete cache contract.

> go ahead, both nonblock fava-events worker and replacing event facts -- do this via subagents; don't poll them, let them complete once they are done, I want to refine with you how fava-observations matches events with active observation filters; we need to ensure this is heavily optimized as this codepath will be hammered so we need some good clever optimizations, not just naively match what can be potential thousands of events per second (at bursts) coming in on the wire from relays with potentially hundreds/thousands of observers with different filters

2026-10-21, current Codex conversation; exact UTC time and session attribution unavailable.
Authorizes targeted event metadata and indexed pending visibility. Observation filter matching
belongs to fava-observations; A43 defines implemented typed SQLite storage.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

> "relay facts" is another stupid fucking bullshit term

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The wording correction and illustrative event shape are recorded in
[Product](product.md#event-terminology).

### Parsed SQLite storage

An agent proposed parsed event fields and indexed SQLite queries, separate event–relay
associations, additive duplicate writes without rewriting immutable events, and measurement of
the ingestion path before and after implementation. The plan included updating the adapter README
to describe the finished design before implementation. The user approved:

> do it

2026-10-23, current Codex conversation; exact UTC message time unavailable. This authorizes the
storage slice deferred under A40. Schema, encodings and indexes are agent decisions; ownership,
matching semantics and public cache interfaces remain unchanged.

> 1. finish cleaning up CacheReads and anything else that still needs updating/cleaning up

2026-10-23, current Codex conversation; exact UTC message time unavailable. Remove the unused
cache result envelope and reconcile current documentation with the implemented targeted reads.

### Limits, relay admission and expiry in the cache's query

> the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.

> an explicit limit wins over a hard cap

> the limit should not be applied by fava-observation, it should be applied by the event cache store instead of by the consumer of it

> it's ok for the event cache to return less on these cases; doesn't need to be perfect -- it should not send invalid events that don't match because of expiration/wrong relays, but the event cache's query is not a hard guarantee that if you ask for x and you get < x that there are no more events. that said, yes, event cache should not return expired events (the cache could be told when an event has expired fairly simply and just delete it, couldn't it?), and yes, the event cache should be told the relays, but the event cache sqlite adapter shouldn't do an expensive join; it should simply return less events.

2026-10-28, Claude Code session; exact UTC times and session identifier unavailable. Recorded as
this spec's A49; the observation side is [fava-observations](observations.md)
A13–A15.

On the cost of reading the cache once per arriving event, the user said:

> this machinery checking the event cache one by one for each one of them seems pretty crazy

and, of what relays send:

> relays sending in hundreds of events within less than a second

2026-11-01, Claude Code session `467915fe-4232-47ca-a9ab-07130e65d4b1`. Recorded as this spec's
A50.

### Relay-specific current versions

> Preserve each relay’s version

> let's agree on what the right design for that fix is; don't yolo/hack it

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The first answers the same-author/kind/d case, t1 only on relay A and newer t2 only
on B: an A-only read must retain A's version. Ordinary unscoped reads remain globally current.
The generic design and selection for a read restricted to several relays need agreement before
implementation. This affects cached version selection as well as live reads
([fava-events](events.md) A58, [Protocols](protocols.md) A17).

> lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message time
unavailable. Temporarily defers the preceding relay-specific metadata requirement. The generic
proposal is retained in
[Deferred relay-specific current versions](../notes/relay-specific-current-versions.md).
Cached global-coordinate selection remains unchanged; its event-date ranking does not mean
last relay arrival. The temporary metadata-view winner was then clarified below
([Protocols](protocols.md) A17).

> latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

> not the coordinate itself... the filter...

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The immediate correction changes "coordinate" to "filter". The temporary metadata
rule uses latest `created_at` through the ordinary filtered-query primitive. Cached version
selection remains generic; `fava-simple-groups` adds no replacement or arrival-order rule.
Per-relay version selection remains deferred ([Protocols](protocols.md) A17).

### Optimistic reads restricted to relays

> give me sensible proposal(s) to make this work properly, without hacks, and in a pragmatic way, not by adding a ton of machinery

> I mean the obvious thing is tht we want the event cache to know that the event WILL be published to relayA while that's is still something that we want to do. I.e. the event cache would need to mark in some way similar to how we associate 'event id x was seen on relay x' but that means 'event id x will be sent to relay x' ? something like that.

> perhaps it could be as simple as having an extra column in the event_id<>relay association table that has `seen_at: timestamp` or `seen:bool` or `pending:bool` or perhaps a different table altogether for intended destinations; not sure. we also need to be sure that new routes are added into this associqtion mechanism as they stream in from the router when routing a publication

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message times
unavailable. The final answer approves the proposal to keep separate temporary intended-relay
associations in the shared logical cache, supplied by fava-publications as its plans change.
This changes the 2026-10-23 exclusion of intended relays from cache admission. The suggested
column names, timestamp and tables illustrate the idea; they do not select a backend schema.

### Resolved deletion markers

> ok, implement the plan using whatever speckkit command is needed

2026-11-25 12:23, Codex session `01a21265-d90a-7800-ab5b-895af0b56847`. Authorizes the
[plan](../../specs/003-fava-event-deletion-markers/plan.md) for storage to apply the marker
instructions supplied by fava-events. The original change-type ruling is quoted in
[`fava-events`](events.md#one-change-type-and-the-relays-the-cache-keeps). A55 records
the storage contract.

### Unified storage for clients and relays (2026-12-03)

> the fire and forget is fine; it's a small cornerstore -- there are no guarantees in life. that's fine that the relay answers with OK true meaning I accepted this event... whether its persisted or not.. its fine if its not fully guaranteed. Yes, perhaps adding a flush() would be useful for shutdown though.

2026-12-03, current session (exact UTC time unavailable). Answering whether `fava-event-store`'s
asynchronous fire-and-forget writes work for `fava-relay-server` and whether adding `flush()` for
shutdown is useful (A56).

> let's just delete them -- we can revisit how to make the restoration of older versions work, but that's very much YAGNI compared to all this stuff youre pointing to

2026-12-03, current session (exact UTC time unavailable). Answering whether replaced versions stay
in storage for `ids` queries and restoration or are hard-deleted on replacement. This changes the
2026-10-23 `superseded: true` / retained-versions behavior: replaced rows are hard-deleted from
storage and `EventCache::versions` is deleted (A56).

> yeah, a reading error can return a result; sounds better for clients too, right?

2026-12-03, current session (exact UTC time unavailable). Answering whether storage reads and
one-shot `query().get()` should return `Result` while live `observe`/`subscribe` stay infallible.
This changes the 2026-10-13 empty-`Vec` / `Option` read-error swallowing on storage reads (A56).

### Historical queries during a relay policy write

> option A

2026-12-20, current Codex conversation (exact UTC time and session ID unavailable). The user
selected the option in the [relay policy batch decision](spiti://note?group=2995f147-4b25-4074-ae03-a32f7ef8a7bb&path=/projects/fava/work/audits/2026-12-20-workspace-and-crates/needs-decision)
under which one concurrent historical query sees the complete state before or after an admitted
relay policy write. Physical persistence can remain asynchronous, as agreed above.

## Assumptions

- A57. **One cache transition per write submission (2026-12-20).** `EventCache::write` and
  `StoreBackend::write` take an ordered `&[EventChange]`. An empty submission does nothing.
  `EventStore` applies the whole submission to pending visibility and retires it together. A
  historical query sees the complete state before or after a submission, including when the
  background writer moves it from pending to physical storage. `fava-event-store-memory` applies
  the changes under one lock, and `fava-event-store-sqlite` applies them in one transaction.
  Physical persistence remains asynchronous. A failed backend write can lose the whole submission.
  This changes the write signatures in A48 and A42.

- A56. **Unified client/relay storage: `CacheError`, `flush()`, `resolve_deletions`, hard-deleted
  replacements, backend-filtered `expires_at`, and `MemoryStoreBackend::unbounded()` (2026-12-03,
  user rulings above; updates A30, A37, A42, A43, A46, A47, A48, A49, A52).**
  - **Fallible reads (`CacheError`)**: `EventCache::query`, `latest`, `is_deleted`, and `count`
    return `Result<_, CacheError>` (wrapping backend read failures cleanly) instead of silently
    returning an empty `Vec` or `None`.
  - **Shutdown flush (`EventCache::flush`)**: `EventCache::flush(&self)` / `EventStore::flush`
    enqueues a barrier on the background writer and blocks until all previously submitted writes
    have finished against the physical backend (used by `fava-relay-server`'s
    `RelayHandle::shutdown()`).
  - **Shared deletion target resolution**: `fava_event_store::resolve_deletions(cache, targets) -> Result<Vec<EventId>, CacheError>`
    resolves NIP-09 `Id` (author-checked) and `Coordinate` (current version `<= before`) targets
    against `EventCache` once for both `fava-events` and `fava-relay-server`.
  - **Hard-deleted replacements and removed version machinery**: `Pending::insert`,
    `Write::record_ids`, `EventStore::write`, `SqliteStoreBackend::write`, and
    `MemoryStoreBackend::write` hard-delete every ID in `change.replaces` alongside
    `change.deletes`. `EventCache::versions` is deleted, `StoreBackend::stop` and
    `EventCache::stop` drop their `restored` parameter (`stop(&self, stopped: &Event, unmark: &[DeletionTarget])`),
    and `EventStore::query` drops replaced-row post-filtering while retaining `deleted_before`
    cutoff checks. Same-session rollback of an unconfirmed local replaceable edit now lives
    privately inside `fava-events` ([fava-events](events.md) A61).
  - **Backend-side expiration filtering before `LIMIT`**: `fava-event-store-sqlite` stores a
    nullable `events.expires_at` (`BLOB`, 8-byte big-endian `u64` matching `values::timestamp`,
    populated from the NIP-40 `expiration` tag on insert) and filters
    `AND (expires_at IS NULL OR expires_at >= ?)` before `ORDER BY ... LIMIT ?`;
    `fava-event-store-memory` skips expired records before `truncate(limit)`. Expired rows no
    longer waste query `limit` slots. `EventStore::query` still guards pending expired records and
    submits cleanup deletes for any unflushed expired event it finds.
  - **Unbounded memory backend**: `fava-event-store-memory` adds `MemoryStoreBackend::unbounded()`
    backed by `LruCache::unbounded()` for in-memory relays and tests without silent LRU eviction.

- A55. **Apply supplied deletion markers (2026-11-25, implementation design).** Both storage
  traits use `EventChange.mark_deleted` for writes and accept an explicit
  `unmark: &[DeletionTarget]` on `stop`. The pending cache and both backends use these values
  to update author-qualified ID keys and coordinate cutoffs. Coordinate marks retain the
  greater cutoff. Unmarks clear a cutoff only on equality. Pending insertion and completion
  use the same instructions and existing submission sequences. Marker-only writes are valid.
  [`fava-events`](events.md) A60 owns tag interpretation.

- A54. **Current intended relays in the shared cache (2026-11-09, user-approved design).**
  fava-event-store keeps an in-memory association between an event and its current intended
  relays, separate from the confirmed relays in `EventWithRelays`. fava-publications owns the
  plans and supplies the full replacement set for each event; the cache neither chooses
  destinations nor interprets answers. Intended associations are not additive: removing an
  intention removes that association without removing a confirmed one. One-shot queries,
  backfills and live admission admit the union of confirmed and intended relays. The ordinary
  filter, limit, coordinate replacement, deletion and expiry rules still apply. The projection
  is shared above the memory and SQLite backends and is rebuilt from loaded publication plans;
  it adds no physical schema or second read path. Existing cache retention remains unchanged.

- A53. **Deferred: relay-specific current selection (2026-11-09).** The user deferred
  separate relay metadata versions after reviewing the generic proposal. The existing global
  coordinate pointer and subsequent relay admission remain unchanged. The store remains the
  single retained event and metadata owner; adapters receive resolved facts from `fava-events`,
  not NIP-29-specific rules. The deferred proposal is in
  [Deferred relay-specific current versions](../notes/relay-specific-current-versions.md).

- A50. **A cheap by-id cache read (2026-11-01, user's words quoted above), implemented.** The
  user's request is the outcome, a cheap by-id read per arriving event with unchanged answers;
  the mechanisms are the agent's.
  - `SqliteStoreBackend` runs WAL with `synchronous = NORMAL` and holds one writer connection
    and one read-only connection, used by `read` and `latest`. It reads the result of
    `PRAGMA journal_mode`; when the journal is not WAL (an in-memory database), the reader is
    the writer connection. A read waits only for other reads, not for a write in progress.
  - `EventStore::stored` and `latest` still snapshot the pending state before the backend read,
    and `complete` still runs after the commit and after the deletion-index update, so a write
    absent from pending is visible to every later read.
  - When every filter names `ids`, `stored` answers pending with one lookup per named id
    instead of cloning and walking the whole pending map, and `query` makes no `latest` call:
    a filter naming an id gets that exact version (A46), so the coordinate state is not
    consulted. Filters that do not name ids keep the previous path.
  - A read by id is a `query` on `ids`; `has_event_id` and a store `save` are not built (A2, A6
    below). [fava-events](events.md) A54 requires the event for an id, not a boolean. A memory
    LRU of events was left open here; [fava-events](events.md) A56 decides against it.
  This replaces A17 and A19 below for the current store and retires A2 and A6.
- A51. **No grouped store writes (2026-11, agent decision).** The writer keeps one commit per
  save. Measured after A50, this machine: first write of a burst 87 µs (was 535 µs); write for
  an event already held from a new relay 13.2 µs (was 253 µs). Grouping saves into one
  transaction belongs to the SQLite adapter (the user's 2026-10-19 ruling, quoted in
  [fava-events](events.md)), and at these costs it saves little. Limits: the burst harness did
  not saturate the writer (about 420 writes/s), so nothing here shows behaviour at saturation;
  delivery to observers is not measured; one machine. **Revisit** when a harness or capture
  drives saves faster than the writer commits them (pending state grows through the burst) and
  commit time dominates the profile. The
  [`fava-delivery-bench`](../../benchmarks/fava-delivery-bench/README.md) harness drives that burst
  (`flushed_ev_per_s` is the writer's throughput) and measures delivery to observers.

- A49. **The cache's query limits, admits relays and drops expired events (2026-10-28, user
  rulings quoted above), implemented.** `EventCache::query(filters, admitted_relays)` takes
  `Option<&BTreeSet<RelayUrl>>` (the exclusive-relay set a scope passes; `None` admits every
  event).
  - **Limit.** Each filter's `limit` applies; a filter without one and without `ids` gets
    `DEFAULT_QUERY_LIMIT` (500, an agent-chosen number for the user's "500 or something like
    that"). A filter without a limit that names IDs gets its ID count, since the IDs already bound
    it (an agent decision: the cap stops unbounded backfills). An explicit limit wins even when
    larger, and the default applies to every query, one-shot queries included.
  - **Ordered, limited read.** `StoreBackend::read` honours each filter's `limit`: the newest
    matches, `created_at` descending. The SQLite backend reads
    `... WHERE <conditions> ORDER BY created_at DESC, seq DESC LIMIT ?`, which `events_time`,
    `events_kind_time` and `events_author_kind_time` serve without a sort when the filter fixes
    one kind (or author and kind) or only bounds time; `seq` is the rowid every index carries, so
    it breaks ties inside the index order (an `id` tie-break would force a full scan and sort of
    the unconditioned case). A filter with several kinds or authors, or a tag condition, takes a
    temporary sort. The memory backend sorts matches and truncates.
  - **Fewer is fine.** The limited read comes first; the cache then drops non-current versions,
    expired events and events neither confirmed on nor currently intended for `admitted_relays`, and reads nothing more to fill
    the vacated places. The answer is not a guarantee that fewer than `limit` means no more
    matching events exist. Relay admission is a set test on the associations the read already
    loaded: no SQL join, no extra read. Unflushed writes that match join the read's result before
    limits apply, so a result can hold more than the backend returned.
  - **Expiry.** The cache never returns an event expired at the query's clock (`Timestamp::now()`,
    NIP-40 `expired`), and submits `EventChange { deletes }` for the ones its read found, so an
    event that expired while the app was closed is deleted rather than lingering.
    [fava-events](events.md) still schedules a deadline for every event it returns or accepts and
    deletes the event then; both deletes are idempotent.
  `versions` reads without a limit.

- A48. **`CacheWrite` is folded into `EventChange` (2026-10-23; see
  [fava-events](events.md) A51); intended admission extended by A54 and marker inputs by A55.
  A57 replaces the single-change write signatures.**
  `EventCache::write(&EventChange)` and `StoreBackend::write(&EventChange)` replace
  `write(CacheWrite)`; `EventCache::stop(&Event, Option<&EventWithRelays>, &[DeletionTarget])` and
  `StoreBackend::stop` replace the unmark-and-clear form of A47. `EventRecord` is deleted:
  `EventWithRelays` is the one type `query`, `versions` and `read` return. A write stores the
  change's event (skipped if ephemeral) and unions its relays, sets the coordinate pointer
  `pointer(change)` (the event's coordinate, unless `superseded`), applies `mark_deleted`
  and hard-deletes `deletes`. `stop` hard-deletes the stopped row, unmarks the supplied
  deletion targets, and moves the coordinate's pointer to `restored` (or clears it) only if the
  pointer names the stopped ID (`if_current` in the overlay, `WHERE latest_id = ?` in SQLite). The
  overlay and both backends use the shared `pointer` rule and apply the same supplied marker
  inputs.
  Confirmed associations link an event to a relay only when that relay accepted it or showed
  it. The physical `event_relays` table has no time or intended rows; A54 supplies temporary
  intended associations in the shared logical cache.

- A47. **Undoing an unconfirmed publication (2026-10-23; see [fava-events](events.md) A49),
  implemented; the write shape is replaced by A48.** A stopped deletion's markers are removed (an ID
  marker is removed, a coordinate cutoff is cleared only when it equals the target's `before`), and
  a stopped current version's pointer moves back or is cleared.
  `EventCache::versions(coordinate)` returns every stored version of a coordinate, replaced ones
  included, newest first. The unflushed overlay applies pointer moves, cutoffs and unmarks as ordered
  operations over the stored state, and an ID marker is a present or removed flag, so a pointer can
  move back and a marker can disappear before the writer runs.

- A46. **Cache owns version selection (2026-10-23, user-agreed; see [fava-events](events.md) A48).**
  `EventCache::query` returns the final answer: current versions for filters without `ids`, the
  exact version for filters naming an ID (a replaced version keeps its row; `coordinates.latest_id`
  is the pointer), no removed event, newest first, each filter's limit applied (A49 adds the default, relay
  admission and expiry). Nothing above the cache re-checks deletion or replacement. Implemented in
  `EventStore::query` over the plain `StoreBackend::read`.

- A45. **Obsolete result removal (2026-10-23).** The cache returns matching `EventWithRelays`
  and targeted coordinate/deletion metadata. fava-event-store exposes no separate
  selection-result envelope, and A46 makes the cache's own query the coherent answer.

- A43. **Parsed SQLite storage (2026-10-23 approved adapter design).** The physical backend keeps
  event ID/public key/signature as binary fields, kind as an integer and content as text. Unsigned
  events have a null signature. Creation times use sortable eight-byte
  big-endian values, preserving the full existing unsigned timestamp range.
  Ordered tag-field rows preserve every field, duplicate and position. Separate event–relay rows
  are keyed by event ID and relay URL and carry nothing else (A48: the observation time was
  removed). Coordinate
  state uses typed kind/public-key/identifier keys and winner/cutoff fields; exact ID/author
  deletion markers retain their existing in-memory lookup index.
  Writes insert immutable event fields and tags once. Same-ID writes can fill an absent signature
  and add the supplied relays. They do not load or rewrite the
  stored event and relay history. Supplied ranks, deletion cutoffs and explicit removals are
  applied transactionally; removal deletes the event, tags and associations while retaining
  coordinate/deletion metadata. The backend does not rank versions or interpret deletion events.
  Bound SQL selects parsed event fields using the existing filter predicates: dimensions are ANDed, alternatives
  and filters are ORed, and each single-letter tag condition uses its name and first value from
  the same tag position. An empty `ids`, `authors` or `kinds` set and empty tag alternatives
  match nothing ([fava-primitives](primitives.md) A19). Backend reads ignore `search`, apply each filter's `limit` as the newest matches (A49), return
  the union,
  and reconstruct only matching events, tags and associations. Event ID, author/kind/time and
  tag-value indexes support candidate rejection. Candidate queries collect each event's fields
  and full ordered tags once; associations are then loaded in sets by internal sequence number. All selection and hydration
  reads share one transaction. A filter exceeding the connection's bound-variable limit is split across one
  alternative set into equivalent queries; this imposes no new filter-value cap.
  `StoreBackend`/`EventCache`, pending visibility, failure reporting and ephemeral exclusion keep
  their existing owners. This replaces full-record JSON persistence; it adds no migration,
  old-schema detection, runtime option or new validation boundary.

- A42. **Targeted metadata and pending visibility (2026-10-21), implemented.**
  `StoreBackend::write(&EventChange)` (A48; first `write(&CacheWrite)`) stores an additive event,
  the coordinate pointer, interpreted `DeletionTarget`s and explicit removals in one update. `latest` returns compact coordinate
  state; `is_deleted` resolves an exact ID/author marker. Logical reads return `None` only for
  failure; default coordinate state/false marker are successful absent results. Pending events,
  removals, coordinate state and ID-deletion keys are directly indexed. Per-update sequences
  ensure completion of an older physical write cannot erase newer pending state. Ordinary ID
  checks use exact in-memory keys; SQLite loads retained keys at opening. The memory adapter
  retains one capacity-bounded LRU across event, coordinate and deletion entries. A43 defines
  SQLite's parsed event/association representation. This replaces A41's broad-facts method shape without changing its
  coherent-source query outcome or failure isolation.

- A41. **Scoped query contract (2026-10-20), metadata shape replaced by A42, publication
  contribution replaced by A46.** `EventCache::query(filters)` returns `Vec<EventWithRelays>`.
  Storage owns same-ID additive merging; ingestion submits each arrival
  without stored-history premerge. A42 defines the current targeted metadata methods.

- A39. **Target cache contract, agent design choice (2026-10-20), implemented by A42.** Replace
  broad `EventFacts` operations with additive event/association updates, explicit resolved
  removals and coordinate/deletion metadata, and targeted reads. Compact coordinate rank is ID
  plus `created_at`; deletion indexes use exact target-ID-plus-author keys and author-scoped
  coordinate cutoffs. These are proposed internals, not user-chosen public fields. Pending
  ID/coordinate indexing is explicitly agreed by the user. Physical completion must not erase
  newer pending state. Concrete method signatures and flush receipts are not selected.
  This replaces A28–A34/A38's broad-facts mechanics for the target, retaining their storage
  ownership and failure behavior.
- A40. **Adapter direction (2026-10-20), made concrete by A42–A43.** Parsed SQLite event fields
  and separate event–relay associations follow the user's decoded-storage direction. A43 selects
  their representation; A42 implements the targeted metadata and bounded memory adapter.
  fava-event-store-sqlite owns transactions and physical write grouping.

- A38. **Historical exploration (2026-10-19), target replaced by A39–A40.** The user proposes
  replacing the broad `EventFacts` exchange with targeted replacement/deletion support and
  unconditional writes of events and event–relay associations. fava-events interprets the event;
  the cache stores the result and owns any adapter-local acceleration. The exact methods, processing mechanism,
  retention behavior and representation remain undecided except for the settled constraints:
  pending state is indexed by ID and coordinate, and relay observation time belongs only to
  the event–relay association table. fava-event-store-sqlite owns write batching. Design below
  records these requirements alongside the current implementation; no extra LRU, shortened key or relay
  numbering is adopted here. See [fava-events](events.md) A39.

- A36. **Read-visible cache and required backend (2026-10-17).** The logical cache owns matching
  reads over received records and their supporting facts independently of physical write timing.
  fava-events always receives this cache; there is no absent-cache or scope read-bypass branch. Named
  support supplies the facts needed for cold-cache incoming relationship decisions. An ephemeral
  record is excluded before it reaches the cache (A35) and never participates in a query.
  fava-events combines coherent query results; fava-observations owns scoped admission and live
  membership. Both use the pure model selector for ordering and limits (A41).
  This replaces A24's cache flag, A30-A31's physical-only visibility and A34's proposal status.
- A37. **Single memory LRU implementation (2026-10-17).** The memory adapter uses one
  configurable-capacity LRU for retained records and their associated support. Eviction follows
  that adapter's retention policy; it adds no archival guarantee, second unbounded history map
  or separate user-facing policy framework. Exact entry representation is an implementation
  decision, not a requirement.

- A36. **Runtime-source removal (2026-10-17), read methods replaced by A42.** The standalone
  source trait and EventStore's implementation of it are removed. Cache dependencies are
  installed once by fava-events; A42 defines the current query and metadata boundary.

- A35. **Ephemeral write eligibility (2026-10-17, implemented 2026-10-19).** `EventStore::write`
  removes signed and unsigned records whose kind `is_ephemeral()` before enqueueing. It preserves
  the retired-id set unchanged, even when no records remain. Reads, adapters, worker ordering and
  error handling stay unchanged. No signature check, read filter, cleanup or migration is added.
  `SqliteStoreBackend`'s former in-memory map, which had instead kept an ephemeral record
  queryable for the life of the process while never writing it to disk, is deleted along with it:
  no backend holds or answers for an ephemeral record, and no backend needs ephemeral-aware code.

- A1. SQLite is the only engine, pinned as `rusqlite` 0.40.2 with its bundled SQLite 3.53.2. The
  user asked for "the latest"; the exact pin is the agent's.
- A2. **Replaced by A50 (2026-11-01).** A read by id is a `query` on `ids`; `has_event_id` and
  `save` are not built. Earlier text: the trait may declare `has_event_id`, `save` and `query`; there is no `get` (a read by
  id is a query on `ids`) and no `count` (removed on the user's instruction, 2026-10-22). The user
  asked for `has_event_id` and spoke of `store.put(event)`; the exact set and the names `save` and
  `query` are the agent's.
- A3. `query` takes the filters and an optional set of sources, not the scope. The
  user said on 2026-09-11 "the store should use this same scope"; the store reads only the part
  of the resolved scope it needs, the exclusive relays, handed to it as sources by
  [fava-events](events.md) and [fava-scope](scope.md). This departs from the user's words and from an agent's
  reply to the user that day ("The scope stays in the store's API, as you asked"); the change to
  sources was never put to the user. Open: whether the store takes the scope or only its sources.
- A4. `save` takes an ordered batch of admitted events with one `Source` for the whole batch,
  applies it in one transaction, all or nothing, and returns nothing per input (the user asked for
  that, 2026-09-14). `fava-events` delivers what it decided at arrival ([fava-events](events.md) A9).
- A5. No `VerifiedEvent` or equivalent validation-status type crosses the store boundary. The exact
  ordinary event value in `save` is an API choice, but it must not turn the store or fava-events into an
  input validator. The source that accepted an input decides checks before it reaches either owner.
- A6. **Replaced by A50 (2026-11-01).** No `has_event_id`; [fava-events](events.md) A54 requires
  the event, which a `query` on `ids` returns. Earlier text: `has_event_id` is exact. It answers from a least-recently-used set of the 4,096 ids most
  recently saved or checked, and on a miss looks the id up in the database. It answers `false`
  for an id that was replaced, deleted, expired or never saved.
- A7. A replaceable or addressable coordinate holds one winner: newest `created_at`, and on a
  tie the lowest id (`fava-primitives`' `Event` order). The loser's row is deleted; an older version that
  arrives later is dropped. No replaced version is kept.
- A8. A NIP-09 deletion by id applies only when the deletion and its target have the same
  author. The store records the deletion permanently, so a target arriving later, from any
  relay, is dropped. Deletion records are never pruned.
- A9. A NIP-09 deletion of an address hides that coordinate's versions whose `created_at` is at
  or before the deletion's; a later version is stored.
- A10. **Removed (2026-10-19).** Described the replaced `Clock`-driven `save` design below
  (`SqliteEventStore<C: Clock>`). The current `StoreBackend` makes no expiry decision of its own;
  NIP-40 expiry is `fava-events`' own responsibility, read from wall time directly with no shared
  `Clock` abstraction ([fava-events](events.md) A23, A29, A30).
- A11. An ephemeral event (kinds 20000–29999) is reported `Dropped`.
- A12. Each held event records every source that supplied it: `Source::Local` or
  `Source::Relay(url)`. Saving an event already held adds the batch's source. A query
  restricted to a set of sources returns only events with at least one of them.
- A13. A query returns each matching event once, newest `created_at` first and then lowest id.
  Its filters are alternatives; each filter's `limit` keeps that filter's first matches.
- A14. Indexes: events by rank (newest first), by author, by kind and by author and kind; one
  row per single-letter tag with a value, with the event's kind; one row per source. A filter is
  read from one index, chosen in this order: `ids`; the smallest of its `#e`, `#p`, `#a`, `#q`
  sets; authors × kinds; authors; the source restriction; the smallest other tag set; kinds;
  everything. A choice that would open more than 4,096 index ranges falls through to the next.
  Each candidate is decoded and checked with `fava-primitives`' `matches_filter`.
- A15. Each event is stored as its JSON text, decoded on every read; ids and authors are stored
  as 32-byte values, tag values as text. Open: the user objected to storing events as JSON in
  NMP's store (2026-07-12, 2026-08-17) and asked on 2026-09-15 whether SQLite stores JSON;
  whether fava2's store should keep a binary form instead is undecided.
- A16. Removed on 2026-10-22: the store has no `count`.
- A17. Durability: WAL journal, `synchronous = NORMAL`, set by `SqliteStoreBackend::open` when the
  database accepts WAL (A50). The database stays structurally sound after a crash; the most
  recent writes may be lost. The store is a rebuildable cache.
- A18. `SqliteEventStore::create` makes or opens the file with the one current layout. There is
  no separate `open`, no schema check, no layout version and no migration.
- A19. One writer connection behind a mutex serializes writes; one read-only connection behind
  its own mutex serves `read` and `latest`, each read inside one transaction, so a read sees one
  committed state. When the journal is not WAL, the reader is the writer connection (A50). This
  lock is the store's own; there is no lock in `fava-events` around it.
- A20. Every trait method reports `EventStoreError`, which can be cloned and keeps the backend's
  error as its source. fava-event-store-sqlite's own error is `SqliteEventStoreError` (`Sqlite`, `Json`,
  `InvalidDatabase`, `LockPoisoned`). The store has no recovery machinery: a failure goes to the
  caller.
- A21. `FilterSnapshot` has no `search` field ([fava-primitives](primitives.md) A12), so the store matches
  filters through `fava-primitives`' `matches_filter` with nothing to ignore.
- A22. The store keeps no account: events read over AUTH as any account are in the one cache.
- A23. The cache has no size limit, eviction or compaction; it grows until the app removes the
  file.
- A24. The scope's cache flag does not decide a save. It only controls whether the scoped operation
  reads stored history. A successful relay publication saves its complete event even when that
  publication used cache off. The store has no scope flag.
- A25. **Removed (2026-10-19).** Described the replaced `Clock`-parameterized
  `SqliteEventStore::create` below. The current `SqliteStoreBackend::open` takes a path only;
  `Clock`, `SystemClock` and `ManualClock` are deleted from `fava-event-model`.
- A26. A store's correctness is fixed by one shared suite: `fava-event-store/tests/conformance.rs`
  defines `conformance!(name, FixtureType)` and invokes it for fava-event-store-sqlite
  (`conformance!(sqlite, SqliteFixture)`), with `fava-event-store-sqlite` as a dev-dependency.
  The macro lives in that test binary, so another engine's fixture and invocation are added
  there.
- A27. **Historical store scale benchmark (removed 2026-10-13, `c11cde96`).** It timed saves and queries
  after filling the store with 10,000, 100,000 and 1,000,000 events from a signed corpus.
- A28. **Proposed direction, not an approved API (Pad r33, reconsidered 2026-10-12).** fava-events may
  know about and coordinate with an optional cache, and may centrally decide whether an incoming
  event is useful. The source-neutral behavior remains valuable. This does not approve r33's two
  independent semantic reducers, a Feed framework, a delivery channel, or an API signature.

- A29. **Historical physical-backend decision (2026-10-13), methods replaced by A42.** `StoreBackend` is below the
  future cache/fava-events composition and returns its own ordinary errors. It writes and reads full
  records (then `EventRecord`, since replaced by `EventWithRelays`), reads named events and `EventFacts` facts, and physically contains and
  removes current records. fava-event-store-sqlite retains deletion events and the coordinate fact last directed by
  fava-events when their current record rows are retired; it makes no visibility, replacement, deletion,
  validation or trust decision of its own.
- A30. **Historical runtime integration (2026-10-14), replaced by A36 and A42.** The optional concrete
  `EventStore<B>` owns one physical backend and implements `EventCache`: a failed physical `read` or
  `read_facts` contributes an empty complete cache read. It queues fava-events-selected full records and retired ids in order; a failed write skips that
  command's retirements. The runtime does not expose a physical error through an
  event read, or decide replacement, deletion, visibility or trust. Ephemeral write eligibility
  is owned by this runtime (A35).
- A31. **Historical cache-read implementation decision (2026-10-14), API replaced by A41.** One `EventStore::read` first obtains
  candidates and then their named support. If either physical call fails, its entire cache
  contribution is empty and only the store status changes. fava-events uses this complete cache read.
  The named support request carries no candidate ids: candidate events and relay information already
  came from the candidate read, so support only supplies what candidates cannot — deletion facts
  and coordinate winners. The backend's named-id lookup remains available and unconditional for
  backend callers that pass their own ids.
- A32. **Same-id physical-record implementation decision (2026-10-14).** fava-event-store-sqlite retains a known
  record's signed event and unions its relays when a later full record has the same id. This is
  physical fact preservation during `write`, not a usefulness, deletion, replacement or visibility
  decision. It lets fresh fava-events input remain asynchronous and read-free while a cache-only signed
  event or relay observation is not overwritten.
- A33. **Expired causal-record implementation decision (2026-10-14).** When fava-events directs an
  already-expired deletion or coordinate winner to the runtime, the backend receives that full
  record and any retired ids in the ordinary queued write. It retains the physical support facts;
  fava-events remains the only owner of whether the event is useful or visible.
- A34. **Historical in-memory adapter proposal (2026-10-14), replaced by A37 and A42.** The proposed
  `fava-event-store-memory` implements the current `StoreBackend` with one configurable LRU of
  full records. All support is derived from retained entries; eviction and removal forget entries
  completely. Constructor names, entry-count capacity and recency policy remain design proposals,
  not additional user requirements. Historical A23's unlimited retention describes the earlier
  file cache, not the proposed memory adapter.

- A52. **A total of stored events, answered by every backend (2026-11-06, agent decision, for
  "total events in event store", quoted in Requested).**
  ```rust,ignore
  let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(SqliteStoreBackend::open(path)?));
  let fava = Fava::new(publication_store, Arc::clone(&cache), pool, routers)?;

  cache.count();  // Some(48_213); None if the backend failed to answer
  ```
  - `StoreBackend::count(&self) -> Result<u64, Self::Error>` and
    `EventCache::count(&self) -> Option<u64>`, with no default body: every backend answers it,
    and `None` is failure, as for `latest` and `versions`. `EventStore` answers with its backend's
    count. The app holds the cache, since it builds it and passes it to `Fava::new`, so `Fava`
    forwards nothing (one door).
  - **What it counts:** every stored event, replaced versions of a replaceable event included (the
    store keeps them; `versions` reads them) and expired events no query has found yet (a query
    that finds one deletes it). It leaves out ephemeral events (never stored), events removed by a
    deletion or by `stop`, deletion markers and coordinate records (not events).
  - **Writes on their way:** `EventStore` reads the backend only. A write still queued is in the
    pending overlay that `query` reads and is not yet in `count`, so just after a write the two can
    disagree. Counting the overlay needs a backend check of each pending id, which a peek does not
    justify. A backend that holds a limit on its contents answers for what it holds: the memory
    store never counts above its capacity.
  - **Cost:** peeks are plain reads on demand, not live (the user allowed this). SQLite runs
    `SELECT COUNT(*) FROM events` on the reader connection: SQLite keeps no row count, so it walks
    the smallest index, linear in stored events, and writes pay nothing. The memory store counts
    its `Record` entries under its lock, linear in the LRU's capacity; the LRU's own `len()` also
    holds coordinate records and deletion markers. A counter kept on every write would make reads
    free at the price of every write (and, in the memory store, of every eviction), which a peek
    does not justify.
  - Every fact on the shared traits exists for every backend (the user's words in Requested), so
    `count` is the only addition.

## Design

### Read-visible records and targeted metadata

`EventCache` is the single storage boundary shared by `fava-events` (clients) and
`fava-relay-server` (relays) (A56). `EventCache::query(&[FilterSnapshot], Option<&BTreeSet<RelayUrl>>) -> Result<Vec<EventWithRelays>, CacheError>`
returns matching non-expired records including logical pending writes. `EventCache::latest(coordinate)`
returns `Result<CoordinateState, CacheError>`, `is_deleted(id, author)` returns
`Result<bool, CacheError>`, and `count()` returns `Result<u64, CacheError>`. Backend read failures
propagate honestly as `Err(CacheError)`; default coordinate state and `false` represent successful
absence (A56). `EventCache::flush()` blocks until previously submitted background writes finish on
the physical backend, and `resolve_deletions(cache, targets)` resolves NIP-09 `Id` and `Coordinate`
targets once for both clients and relays (A56).

The cache query returns the final answer: replaced versions are hard-deleted on replacement
(`change.replaces`) and deleted events are hard-deleted (`change.deletes`), so no replaced rows
remain to filter out or waste `limit` slots; expired events are excluded inside each backend before
`limit` (with unflushed expired rows guarded and deleted by `EventStore::query`); results are
ordered by descending `created_at` then ascending ID with each filter's `limit` applied (its ID
count when it names IDs, else `DEFAULT_QUERY_LIMIT = 500`; A49, A56). A filter without `ids`
excludes any event at or before its coordinate's `deleted_before` cutoff. `EventStore` provides
pending visibility, intended-relay admission, cutoff enforcement, and ephemeral write exclusion
once above every backend, so `fava-event-store-sqlite` and `fava-event-store-memory` stay plain
storage. `EventCache::write` merges same-ID signatures and confirmed relays idempotently;
`EventCache::stop(stopped, unmark)` hard-deletes an unpublished event, unmarks its deletion
targets, and clears its coordinate pointer if current (with no `restored` parameter and no
`EventCache::versions`; A56).

Relay-restricted admission accepts confirmed or current intended associations (A54). The
returned `EventWithRelays` still contains confirmed provenance only; the cache supplies intended
associations separately for ordered live admission changes.

The required cache owns received-data visibility and physical storage. `fava-events` and
`fava-relay-server` supply additive events, confirmed relays, chosen ranks, replaced/deleted IDs,
and interpreted deletion markers. Current intended relays are a separate in-memory association
supplied by `fava-publications` (A54), never persisted as confirmed provenance. `created_at` never
changes with another arrival.

The cache indexes pending events/removals, coordinates and exact deletion markers by key rather
than scanning the write queue. Submission sequences prevent older completion from deleting newer
pending state. `EventCache::write` accepts ordered changes together. A historical query sees each
submission as one state change, whether it is pending or already persisted (A57).

The logical cache excludes ephemeral records entirely: `EventStore::write` drops the change's event
when its kind is ephemeral before it reaches the pending queue or a backend, while still applying
the change's `deletes` and `replaces`. The same exclusion applies to ephemeral event–relay
associations.

`fava-event-store-memory` supports both capacity-bounded LRU (`MemoryStoreBackend::new`) and
unbounded storage (`MemoryStoreBackend::unbounded()`, A56). Records, coordinates and deletion
markers share the cache map, and `read` filters expired entries before `truncate(limit)`.

### SQLite storage

`fava-event-store-sqlite` stores each event once as parsed fields with binary IDs, keys and
signatures, a nullable 8-byte big-endian `expires_at` (`BLOB`, matching `values::timestamp`; A56),
and its full ordered tags as one JSON column. Each event has an internal integer sequence number
(`seq`, an explicit primary key so it survives `VACUUM`); the 32-byte ID appears once, in a unique
index, and the secondary indexes, searchable tag rows and relay associations refer to `seq`.
Searchable tags follow NIP-01: only single-letter tag names and only each tag's first value are
indexed, as `(name, value, seq)` rows with no positions and no separate index. Removing an event
(via `change.deletes`, `change.replaces`, or `stop`) deletes its event row, tag rows, and relay
associations while retaining coordinate/deletion metadata. Indexed SQL filters
`expires_at IS NULL OR expires_at >= ?` before `ORDER BY created_at DESC, seq DESC LIMIT ?` (A49,
A56), then loads relay associations in sets within the same read transaction.

Event–relay associations have their own table. An arrival inserts the immutable event and tags
once, upgrades a missing signature when supplied, and merges each supplied relay association
without reading stored event or relay history. A relay row exists only for a relay that accepted or
showed the event, and holds no time (A48). Typed metadata stores already-interpreted caller
decisions. `fava-event-store-sqlite` owns prepared operations and transactions; the logical cache
retains pending visibility and excludes ephemeral records before they reach a backend (A43, A56).

## Replaced cache-store design (historical)

The following earlier design assigned selection, expiry, and caller failure policy to the store.
It is historical and does not constrain the current `StoreBackend` slice above.

### The contract

`fava-event-store` holds the `EventStore` trait and `EventStoreError`, and nothing that runs.
An app constructs a store and hands it to `Fava` as `event_cache`, which builds `FavaEvents` over it;
fava-events always has one, and only `fava-events` calls it ([fava-events](events.md)). Relays, subscriptions, publications and the `fava`
facade never see the store's type.

The contract names the `has_event_id`, `save` and `query` capabilities (A2). Its concrete
Rust signatures are not settled here; in particular, `save` takes no `VerifiedEvent` or other type
that carries a validation judgment (A5). `Source`, the retired source-carrying `EventRecord` and `Clock` came from
`fava-event-model`, shared with [fava-events](events.md).

- **`has_event_id`** says exactly whether the store holds a visible event with that id (A6).
- **`save`** stores a batch of admitted events received from one source (A4, A5). The store
  applies every Nostr rule itself, inside the same transaction:
  - replacement: one winner per coordinate; an older version is refused (A7);
  - NIP-09 deletion by id, same author only, remembered so the event is never stored again
    (A8); deletion of an address up to its time (A9);
  - NIP-40 expiry by the store's clock (A10);
  - ephemeral events are never stored (A11).

  A later event in the batch can replace or delete an earlier one. A copy of a held event adds
  its source (A12). `save` reports nothing per input.
- **`query`** answers any NIP-01 filter from indexes: `ids`, `authors`, `kinds`, any
  single-letter tag, `since`, `until`, `limit`, several filters at once (A13, A14). It can be
  restricted to events received from given sources (A3, A12). It returns records (the retired `EventRecord`), each
  with every source of its event.

Reads and saves are synchronous: a query returns its results in hand. Each read sees one
committed state (A19). Expired events never come out of a read (A10). The store knows Nostr's
general rules and no protocol's meaning, and keeps events with malformed tags as they arrived.
fava-events are stored in plaintext; the device is trusted. Nothing that comes out of the store is
validated again. There is no account (A22) and no size limit (A23).

The store is a cache. Durability is each store's choice, and losing recent saves is acceptable
(A17). A failed operation is reported to the caller with its backend cause (A20); there is no
recovery or fault-protection machinery.

### fava-event-store-sqlite

`fava-event-store-sqlite` provides `SqliteEventStore<C: Clock = SystemClock>`, the SQLite event
cache store (A1). It is cheap to clone; clones share one database.

- `SqliteEventStore::create(path, clock)` creates or opens the file with the current layout, in
  WAL mode (A18). It takes the clock the store reads (A25).
- One writer connection applies saves; read-only pooled connections serve queries
  (A19). `synchronous = NORMAL` (A17).
- Tables: `events` (id, rank, author, kind, expiration, JSON), `tags`, `sources` with `relays`,
  `winners` (one per coordinate), `deletions` (id and author), `deleted_until` (per coordinate)
  and `expirations`, with the indexes in A14. Each event is stored as JSON (A15).
- A save first deletes events whose expiration has passed, then applies each event of the
  batch. A replaced, deleted or expired event's row, tags, sources and expiration entry are
  deleted with it.
- `has_event_id` answers from its recent-id set, falling back to the `events` table (A6).
- Construction and open errors are `SqliteEventStoreError` (A20).

### Proving a store

A store is correct when it passes the conformance suite in `fava-event-store` (A26): rules in any
arrival order, every filter field and combination checked against a plain scan, source
restrictions, batches, concurrent reads and saves, reopening a file and
recovering after an aborted process. Adding an engine means a new crate that implements
`EventStore`, plus its fixture and a `conformance!` invocation in `fava-event-store`'s
conformance test (A26); nothing else in fava changes. The [SQLite ingestion diagnostic](../testing.md#performance)
measures store performance through event intake, writing, backfill, and queries.
