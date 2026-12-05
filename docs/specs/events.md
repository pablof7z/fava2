# fava-events

How `fava-events` owns shared event knowledge and its changes, using the shared values in
`fava-event-model`. Stored matching reads are in [fava-event-store](event-store.md); live filtered
views are in [fava-observations](observations.md); relay demand is in [fava-subscriptions](subscriptions.md).
How events arrive from relays is in [fava-relay and fava-relay-pools](relays.md), and
how the app's own events are published is in [fava-publications](publications.md).

## Requested

> "forged kind 10002" -- we already addressed that; all events MUST be validated on the way in from the relays so "forged" should NEVER reach anything, not on 10002 or on ANY event kind. …

2026-07-12 14:55, Claude Code session `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`. Said in an NMP
session; fava2 replaced that work, and the rule is the one this area implements: every event from a
relay is checked before anything else sees it.

> the reason why I think reading from the outbox via a separate thing creates a second path of what should already be being served through one path; livequery must already serve stuff from the pending items, otherwise if I publish something we need to fake the optimistic publishing synthethically, but if the "pending publications" behaves exactly like a relay it's just another entity (like a relay) that sends us an event.
>
> I might be persuaded that my thinking here is not correct, so feel free to push back, it's more of an instinct that I have

2026-07-26 23:35, Claude Code session `d736eb69-e133-4baa-a046-666d7e0bb2ec`. NMP session.
*Adjacent* (publications, subscriptions): the app's own pending events reach observers through the
same path as relay events. The user called it an instinct, open to pushback; the 2026-09-15 entries below
restate it for fava2.

> … 2. ideally the app is able to peek into what events came from what relays, again, just as something that engine.observe or livequery or whatever, already provides apps (again, this is also required regardless of nip29; any REQ needs to be able to explain from which relays we receie different things). …

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. An agent listed
implications of NIP-29 groups on several relays; this is the user's answer to its second item. It is why an
accepted event records every relay it came from.

> … when relayA sends us event 1, and its the first time we see event 1, we validate the event signature to ensure it's not forged *before* storing in the database and before relaying it to any part of the app that wants this event.
>
> when relayB sends us event 1 after we have already verified event 1's signature (because relayA already sent it or because it was already in our database somehow) we skip signature verification but we byte-for-byte check that the signature is what we expect.
>
> when relayA or relayB sends us a bad signature (because it fails schnorr validation or because its byte-for-byte != of what we expected) we flag that relay as evil in some way and we, in some way, let the app know, or ban the relay or something like that (I don't know if this is designed anywhere in NMP yet, if it's not, let's just add it as a gh issue withe BDD scenario to tackle later)

2026-08-12 18:11, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`. NMP session. The first
two paragraphs are rules; flagging a relay that sends a bad signature is an idea the user left for later,
not settled.

> "l JSON is signature re-verification" > idiotic; if the event is in the database we have already verified it's signature -- and even if we hadn't we can keep the signature already parsed anyway

2026-08-17 15:14, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. NMP session.

> whatever the fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST -- THAT'S IT

2026-08-17 15:15, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> … why do you think that's a violation?

2026-08-17 15:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. An agent had said
that comparing an incoming copy's signature with the stored one ("accept on match,
reject-as-misbehavior on mismatch, schnorr only for unknown ids") only looked like a violation of
verify-once; the user asked why anyone would think it was one.

> jesus fucking christ, write in some fucking internal fucking document about the fucking database the following:
>
> * events are fucking validated fucking once via schnorr when their event id is first seen coming from a relay and they need to be fed into the database
> * events in the db are KNOWN to have the right fucking signature
> * when a relay sends us an event for which we alrady have the fucking signature checked via schnorr we *can* do a string comparison to validate its good; if it's not good we know the relay is evil and can do something about it
> * events going out from the database MUST NOT BE FUCKING VALIDATED …

2026-08-17 15:30, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d` (sent a minute
earlier without its last line, which asks for a check of corner cases).

> 1. then just compare the signatures, if equal then that relay sent a good event, if not equal skip it …

2026-08-17 15:47, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. An agent asked how to
check a copy whose signature is already stored; the user chose a plain comparison.

> delete a post => delete from the feed instantly.
>
> and no, it doesn't cost a bunch of fucking checks -- you mark it as deleted in the events database right away, you find active live queries that would match the deleted event and tell them to remove that event from their live query.

2026-08-18 21:06, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. NMP session; it is
the rule behind streaming a deletion's removals to open watches.

> REQ-evt-006: Leave up to the apps; but when we ingest a kind:5 (or when we publish one from the app itself), the ingestion of the kind:5 that deletes events (assuming they are deleted by the same owner, i.e. pubkey1 can’t delete pubkey2’s event), the kind:5 event is ingested and the deleted event is marked as deleted (such that the same event is not refetched and resucitated later)
>
> req-evt-008: when a replaceable event is [replaced] the [replaced] one must be immediately dropped. Auto-cancel. …

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. An agent asked the user to rule on
candidate requirements for a rewrite; these are the user's rulings on the two about events. *Adjacent*
(event-store): keeping the deletion so the event is not resurrected is the store's.

> … This is SO fucking obvious, you better fucking generalize the fuck out of this to ANY other crate; yes, I want fucking SRP and composition and proper fucking software engineering, not fucking every single crate reinventing electricity, atoms, the sun. Each fucking crate should concern itself with what it fucking does, not with the rotation of the axis of the fucking earth!!!

2026-08-24 13:40, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Answering an agent's line that
protocol decoders "do not verify trust, ids, signatures, or generic bounds". *Adjacent* (protocols):
checking ids and signatures is this area's job alone; no other crate repeats it.

> btw, there's a ton of invented "checks" that are totally made up, 4096 blah blah, 4kb of blah blah -- maximum amount of tags -- you've mentioned a bunch of this shit. if those stupid limits are there because of some stupid rust thing that requires having some limits, I'm fine with keeping them I would rather we don't but ok, whatever, if we must keep them, we keep them -- but if we can get rid of them that would be a lot better. …

2026-08-26 13:30, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Session in the earlier fava
repository. *Adjacent* (product): it bears on the fixed sizes in this area, the 4,096-entry memories
of A5 and A8 and the 30-event relay batches of A18.

> this is a terrible design, isn't it? should a single crate decode the relay's message and route it to the right consumer of that message?
>
> for example if a subscription on relay1 was created with id sub1, shouldn't whatever receives subscriptions' events receive the payloads it cares about?
>
> or if I try to publish something shouldn't the thing that is doing the publishing receive whatever comes back for that [ "EVENT" ] it ends up publishing?
>
> this current design sounds like a free-for-all

2026-08-31 12:40, Pi session `01a057cb-16cb-7fc6-a799-0df50038e4de`. Session in the earlier fava
repository, reacting to several crates each decoding relay frames; the user re-sent it to two other agents
within minutes. Its second paragraph, that whatever opened a subscription receives that
subscription's events, is changed by the 2026-09-14 18:30 and 18:35 entries below: nothing reads
events from a relay subscription, and every event goes through `fava-events`.

> absolute bias towards validating what is strictly necessary.
>
> validating if an event has the right nostr signature is important for the protocol.
> validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them …

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. So an event is refused
only for a bad id or signature.

> … it should be perfectly possible to be offline, publish a kind:1 p-tagging someone's pubkey
>
> the event becomes immediately visible (as unsigned if the signer is not yet available because we're offline) in observers that have filters matching the new event. …

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, asking for a local-first
document. *Adjacent* (publications, subscriptions): the app's own event, signed or not, reaches the
observers whose filters match it (A19).

> … * how do we efficiently multiplex such that a subscription that executed in relay1.com for a certain filter ends up being matched if another subscription retrieves events that match from another relay (assuming the first subscription didn't say *exclusively* from relay1.com) …

2026-09-03 21:22, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, one of several topics the user asked
to be investigated.

> I also wonder where do we put a reconcilier to efficiently multiplex events.
>
> for example
>
> an observation starts for kinds:[1111] in one part of the app, stuff is read from the event cache and handed over to that observation, another observation starts asking for kinds:[1111], authors:[1] which causes fava to connect to 1's outbox relay r1.com, we find some new kind:1111s from author 1. Data comes in from the relay into fava, the first observation's filter matches the incoming event so it receives it.
>
> How should this work so that we are constantly evaluating, efficiently, filters from the distinct sources that can come in and multiplexing them to all the interested parties?

2026-09-03 21:59, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> I dont think we need that

2026-09-04 05:26, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. An agent proposed
`EventVersions::{Current, Retained}`, where `Retained` keeps replaced versions of a replaceable
event; the user declined it.

> 1

2026-09-04 09:25, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. An agent asked whether the
first version's events should stay in memory behind an adapter (1) or be made persistent with SQLite
(2); the user chose 1.

> no adapter needed for publishing queue storage; the lack of providing a storage adapter for events means no events can be stored

2026-09-04 09:26, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. fava-events could then run without a
store. Changed by the 2026-09-14 15:18 entry below: a store is required.

> … also, when you say the logical query maintains "its current results", does that mean that we literally keep in memory the result (i.e. the full event) for each observation?
>
> so for example if we have two observations with alice's kind:0 we would have the event mapped in memory twice?

2026-09-09 21:09, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. A question; it bears on
whether observers of the same event share one copy of it.

> remove "changes_since" thats absolutely insanely hrorible! how is that not just a fucking feed that gets drained whenever a subscription emits some fucking signal???

2026-09-10 12:07, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent*
(subscriptions): said of subscriptions; a watch in this area works the same way, a queue drained
after a wake-only signal.

> unsigned publications need to be included (i.e. I should be able to publish something while offline and see it as an unsigned event because my signer is not available right now) …

2026-09-10 20:28, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent*
(publications, subscriptions).

> … A subs starts for filter kinds 1 use cache only and says to not hit any relay so whatever comes from other subscriptions should match it
>
> Then a sub starts for kinds 1 for Alice and bob
>
> How does the first sub get the events that assess streaming in? What’s the big o of how we match these things? Have we stressed tested with real data?

2026-09-11 09:27, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, arguments of an
`/explain` command.

> … The rebuild the whole db per accepted event is obviously completely unacceptable and must be properly designed.
>
> An algorithm to match incoming events with watchers obviously needs a properly optimized algorithm that’s stress tested and with its performance measured.
>
> What algorithms can you come up with?

2026-09-11 12:06, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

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

> Watch doesn’t belong in the store; it belongs in fava-events
>
> Expire shouldn’t be something an outside caller calls; the store should apply expiring events
>
> The ingester shouldn’t be coupled to event store.
>
> Events come from relays, they are sent to fava-event which multiplexes the event to interested observers, and sends it to the event cache.

2026-09-11 13:38, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
list of decisions on splitting the store from `fava-events`. The order in the last line, deliver and
then store, is changed by the 2026-09-14 11:05 entry below.

> I had talked to you many times about the concept of using fava.scoped(…) as a way to set stuff like
>
> Cache use true/false
> Hit relays bool
> Which relays to read/write
> Exclusively get results from those relays or any
> Account to be used (in case relays are/might need AUTH, or for publishing
>
> I think the store should use this same scope, as well as fava-events, fava-publish

2026-09-11 14:10, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (scope):
a watch takes whether it reads stored history from this scope.

> Request::from shouldn’t be kept because of a fucking test! /cohesive ! /simplify
> …
> 2. “Under its lock”? What lock? Giving events to the cache store should come after sending it to matching active subscriptions. As a fire and forget.
> …
> 10 no. Also, ephemeral events should never be written to the cache. One ray REQ serves several subscriptions but it’s not the event cache the one that multiplexes to active observers like I said a million times! It’s fava-events the one that matches and delivers to active subscribers. Event cache is completely separate responsibility!!!

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
numbered questions on the store and scope design. "10 no" answers the agent's item 10, "`cache:
false` affects reads only, and every event is still written to the cache": a scope with the cache
off does not write to the cache (A26). That interpretation is replaced by the 2026-10-12
correction quoted below.
The first line is about `Request::from`: it is not kept
because a test uses it. Storing after delivering, fire and forget, is changed by the 2026-09-14 11:05 entry
below.

> … 8 caches that can support it should allow starting the subscription with results sync; up to the cache (send a sonnet subagent to see how ndk’s NDK.subscribe() supports bringing in results synchronously as well as emitting them async afterwards depending on cache adapter)

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering the eighth
of an agent's questions.

> The main performance measure im interested in is the multiplexing of incoming events from different su subscriptions to different observers

2026-09-14 06:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (product,
verification).

> … Adopt side-thread design …

2026-09-14 11:05, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, an answer to an
AskUserQuestion. An agent asked whether to keep the planned design (deliver first, store fire and
forget, Nostr rules in the stores) or adopt a design from a side thread: store before notifying,
a store that only queries and saves, and `fava-events` applying the Nostr rules under one lock. The
user chose the side-thread design. This changes the 2026-09-11 13:38 and 15:42 order: an event is
saved before it is delivered. The same afternoon the user put the Nostr rules back in the store and
removed the lock (entries below); saving before delivering still holds.

> … Isn’t it fucking obvious that this fucking belongs on the event store individual implementation???? Why on earth would fava-events absorbe responsibility of WHAT the fucking store needs to do to update the event source????! Why???! It’s SO obviously a COMPLETE violation of boundaries! I don’t understand how you can think this belongs in fava-events. …

2026-09-14 12:42, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, about an agent's
item "Repeat copies cost one store query" placed in `fava-events`: recording another relay for a
stored event is the store's work.

> Yes. We can demand from event cache a best-effort (meaning, doesn’t need to be perfectly accurate, no false-negatives, can have false-positives) O(1) has_event_id(id) function. A simple LRU at each event cache store gating that would get 99% of the performance benefits.

2026-09-14 12:50, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent had listed
six places where its design pushed storage work into `fava-events`, among them that `fava-events`
only needs to know whether an event is new, and that skipping signature checks by reading the store
couples verification to storage; the user agreed and proposed the presence check the user.
*Adjacent* (event-store): `fava-events` uses it to tell a copy from a new event.

> Jesus Christ you’re so stupid. The has event id function would return null or something when false/true is unknown. Ffs. If needed the function could accept a “force check” to check the actual db to get a final decision. Or even without that a simpler, when unknown it fucking checks the fucking database for that fucking id. Even if its not o(1) on those rare fucking checks you piece of shit

2026-09-14 12:55, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, rejecting an agent's
"`false` means definitely not stored and `true` means maybe". *Adjacent* (event-store).

> What lock? Why is a lock necessary at all? Are you fucking kidding me???
>
> “Take the lock. Ask again. Hand the copy…” what on fucking earth is wrong with you????
>
> Even verify the ID is retardedly wrong; only verify the event and signature if it’s going to be ingested because it’s a new fucking event!!! …

2026-09-14 13:16, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Verifying only a new
event is done by master (A3).

> It obviously belongs to the store implementation to reject an older event on same coordinate during the store.put(event) …

2026-09-14 13:36, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent asked how to
handle two versions of one coordinate arriving at once: a lock, or converge after writing. *Adjacent*
(event-store).

> can you, for the love of fucking god stop overcomplcating things???!?! why on earth would event-cache-stores' save FORCE implemetnations to return a result of what happened, return a commit number, why? DO LESS. BE LESS FUCKING MIDWID-CLEVER-- WHY ARE YOU ADDING ALL THIS SHIT I NEVER ASKED FOR!?!?!??!??!?!?!?!?!

2026-09-14 13:53, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent*
(event-store): what `save` hands back to `fava-events`.

> wtf is events.accept saved vs delivered?
>
> remove duplicate, not needed.
>
> why is "refused" there?
>
> all your shit always feels so yanig man

2026-09-14 14:03, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, about an agent's
`accept` result that told saved from delivered and reported duplicate and refused events.

> huh? I dont understand.... this all sounds completely stupid to me.... a fucking filter is added from a subscription... fava.subscribe({ kinds:[0], authors:[alice]}).... while the fucking subscription is kept open the fucking thing gets the right event.... I don't understand your retarrded monday vs tuesday question, but it smells like this is more of your retarded overcomplciation shit

2026-09-14 14:07, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent asked whether
watches should apply replacement, deletion and expiry themselves, or `save` should return the ids it
removed.

> fava-relay is fanning-out????!

2026-09-14 14:07, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, on learning that `fava-relay`
also matched filters and handed events to its own readers.

> what??? so you want to keep multiple ways of receiving events.... why? what's the fucking point of this shit you want to keep? what fucking "current state" views???? MAN IM SO FUCKING PISSED OFF AT YOU

2026-09-14 14:09, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent had asked
whether fava keeps yielding "removed" items for replaced and deleted events, or whether "current
state" views such as follows keep only the newest version themselves while fava just streams
events.

> that's supposed to fucking happen on fava-events, isn't it ???

2026-09-14 14:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, about the relay's own fan-out
loop.

> I DONT CARE YOU ARE NOT PROPOSING THEM! YOU ARE SUPPOSED TO MAKE THINGS /cohesive NOT ADD HACKS ON TOP OF FUCKING HACKS YOU FUCKING PIECE OF WORTHESSS SHIT!

2026-09-14 14:10, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent asked whether
a subscription should be only the stream of events the store kept, with no "removed" items. The user did
not choose; the user told the agent to make it cohesive.

> sure, whatever

2026-09-14 14:22, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent asked whether
`save` should return `Changes { kept, removed }`, with watches applying only what it lists; the user
agreed. The 15:28 and 15:55 entries below question it; what `save` returns is not settled (see
[fava-event-store](event-store.md#requested-not-met-by-master)).

> no, the only valid architecture is
>
> app says smoething like fava.subscribe(\<filter>)
>
> for the event filling part (i.e. not for the "use these relays in this way, execute these filters in this way, etc ,etc"), that subscription is registered into fava-events to get the backfill of whatever fucking matches the filter on the event store and then registers the observer shit

2026-09-14 14:25, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, rejecting a relay-level
fan-out kept beside `fava-events`.

> it MUST be removed openspec-propose -- a store is required

2026-09-14 15:18, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. An agent had defended the relay
fan-out as a contract for consumers without a store. This changes the 2026-09-04 09:26 entry: fava-events
always has a store.

> what I want to be able to do is for an app to be able to say "let sub = fava.subscribe(\<filter>)" and be able to know when the subscription has EOSEd or been closed, events are received by the sub observer in some way, but certainly fava-relay mustn't re-relay the events from fava-events. …

2026-09-14 15:23, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (subscriptions,
relays).

> in this design, doesn't fava-events hold a list of all events that any subscriber has loaded in memory?

2026-09-14 15:25, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> why does save() need to return `kept`?

2026-09-14 15:28, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> I'm still not following....
>
> app does app.subscribe(\<filter>)
>
> the observer is registered on fava-events with the filter and backfilled with whatever matches from the cache.
>
> so now we know "this observer has event with id 1,2,3 and 4" which means that someone has an interest in the event payloads with id 1,2,3,4.
>
> the relay sends on the wire, via fava-relay a new event 5 that replaces event id 1 (same coordinate) and a new event with id 6 and event id 7, which deletes event with id 2. They go into events::accept().
>
> Without knowing anything about the store, fava-events can know, at the time of receiving each event:
>
> event id 1 is the best version of alice's kind:0 -> send it to any active subscribers' with that filter
> 2,3,4,6 events are just streamed into the subscription
> event id 5 becomes the best known version of alice's kind:0 -> send it as the current best known version of that coordinate to active subscribers
>
> event kinds, all authored by alice:
>
> 1,5 = event kind 0
> 2,3,4,6 = event kind 1
> 7 = event kind 9 (deletes event id 2)
> …

2026-09-14 15:43, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The rest of the
message is a design the user pasted from ChatGPT "in case its useful"; it is not the user's. At 15:55 the user
corrected kind 9 to kind 5.

> I don't know if we need to keep the event in memory on fava-events, I thought that you said that was the case to avoid two subscribers of the same event from having to duplicate the memory to hold both events; my simplified version also works without holding the event; simply whenever there's a replaceable event coming in we check in an LRU "what's the currently known best version of coordinate X" if what comes in is worse we ignore, if its better we update the LRU and proceed (i.e. send to the store + subscribers), if we don't know we ask the store what's the created_at of that coordinate.
>
> 1. I made a mistake on kind 9<>5... fucking obviously....
>
> 2. whatever, I don't care. if it comes to it fava event store's put can emit a signal so that we know when an event that has already been deleted was attempted to be stored, so we can send a signal to all subscribers "event id is actually dweleted" -- doesn't matter much really

2026-09-14 15:55, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, answering an agent's
questions on holding events in memory and on a deleted event sent again. Together with 15:28 it
questions the 14:22 agreement without deciding it: the user asked why `save` needs to return kept
events and described `fava-events` knowing the best version of a coordinate from its own memory,
asking the store when it does not know. That `save` then returns nothing was an agent's reading, not
the user's; what `save` returns is not settled. Item 2 is an idea, not
settled.

> what's "Events::{query,count}" for?

2026-09-14 16:23, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> remove

2026-09-14 16:24, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent recommended
removing `Events::query` and `Events::count`, because only tests used them, leaving `fava-events`
with `new`, `accept` and `watch`; the user agreed. Both are removed (A13).

> why would fava-router-* talk to fava-events instead of using fava.subscribe(.... like any other caller???

2026-09-14 16:26, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent* (routing):
only fava-subscriptions reads `fava-events`.

> why does fava-relays need to query the store???

2026-09-14 16:38, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent* (relays).

> no, fava-relay MUST NOT check signatuer itself, not a fucking chance you moron

2026-09-14 18:29, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent asked whether
`fava-relay` should verify events before handing them to its readers.

> there should be NO readers of relay.req() -- it doesnt send events to consumers -- they go through fava-events always

2026-09-14 18:30, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. This changes the
2026-08-31 entry's second paragraph.

> did you write on the spec that relay.req() is not something that consumers use to receive events directly and that events go through fucking fava-events?

2026-09-14 18:30, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> YOU JUST FUCKING LOVE ADDING DOORS TO DO THINGS IN A MILLION DIFFERENT WAYS DONT YOU MOTHERFUCKER?!?!??!?!?!

2026-09-14 18:31, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent had listed a
separate search path and another way for events to reach readers.

> THERE ARE NO DIRECT CONSUMERS, FUCKING NONE!

2026-09-14 18:35, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. An agent asked yes or no:
should low-level consumers read events straight from a relay subscription?

> like, fucking outbox and routers DO NOT FUCKING TALK TO THE FAVA-EVENTS DIRECTLY, THEY FUCKING USE FAVA.SUBSCRIBE .... CANT YOU USE AT LEAST FUCKING DO THAT??!??!!

2026-09-14 18:37, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent* (routing).

> a req stores what the relay sends??? no... that's totally wrong... a REQ should send whatever fucking came in the wire so that fava-events processes it in whatever way it sees fit

2026-09-14 18:47, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> once all this lands, how will the event matcher work? we can't naively match against all active observers, we need an algorithm to narrow down the search field intelligently

2026-09-14 21:14, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> … fava.query/count having the "restricted to sources" -- isn't that what .scoped() is for? that sounds like a different way of expressing the same thing which is something we explicitly dont want …

2026-09-15 07:36, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (scope,
subscriptions): said of the facade's query and count; it also bears on source-restricted reads in
this area (A12, A13).

> explain how does the event<>observers multiplexer algorithm work? I'm assuming we don't walk all the observers for all events, right?

2026-09-15 08:55, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> why would e and p be special in any way? I could have a filter for "#I" or "#n" or whatever.
>
> and also, just because it matches on "#p":[alice] doesn't mean it won't match other observers, right? like maybe I have many observers:
>
> 1. authors:[bob]
> 2. "#p":[alice]
> 3. "#e":[id1]
> 4. "#H":["monkey"]
> 5. "#t":["yup", "yap", "yyy"]
>
>
> an event with { pubkey: bob, tags: [ [ p, alice],[e,id1],[H,monkey],[t,yyy] ] } must match ALL 5 observers.

2026-09-15 09:10, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, while an agent explained the
matcher.

> ok, and the hashing part, kind 3s with thousands of p tags is completely normal, if we, for example, retrieve a WoT calculation, that would get hairy very fast in terms of performance with all the hashing? …

2026-09-15 09:14, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. A question; it names a load the
matcher must handle.

> json parsing, signature verification, id verification, all that stuff is costly -- I want to understand when and how we are gating these expensive operations.
> …
> * do we properly gate when we do sig verification so we don't sig verify unnnecessarily?
> * do we properly gate event id so we don't cerify it unnecessarily?

2026-09-15 09:30, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`.

> … fava-events should literally not know anything about 'network' -- the fact that there is code that says "network" is already wrong. and this is just an example -- not the only wrong thing in all the stuff you listed.

2026-09-15 10:42, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> … you say unsigned publications dont belong in fava-events -- where would you put them? …

2026-09-15 10:54, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`, a question in a longer message
about subscriptions and scope.

> … `Publications::unsigned` should likely not exist -- no, it should definitely not exist.
>
> someone, perhaps fava-events, just asks to fava-publications, in the same way it asks to whatever event cache exists "hey, I have this new observation thingy with this filter, what events do you have stored that match it?" it also asks fava-publications "hey, do you have a filter that matches this thing?" and when a new fava-publication happens fava-publications sends it to fava-events accept() thing, yes, even before its fucking signature arrives. …

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. *Adjacent* (publications,
subscriptions). Open for this area (A19): master keeps the unsigned Event out of `fava-events`.

> … fava-events doesn't have "pending rows" -- it just has no rows. the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field you fucking motherfcuker, stop inventing bullshit that's not needed! its a fucking event!!!!! When a signature fucking arrives and the signed event is .accept(signedEvent) again, it would just be fucking delivered to the fucking observers that are interesetd in something that matches its fucking filter!!! in the exact same fucking way that a repleaceable event arrives and observers receive "this is a better version", when a signature arrives its just sent again with the fucking signature. …

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. Open for this area (A19).

> both EventAcceptor and RelayContext sounds insanely bad -- it smells like a grab bag of bullshit that shouldn't exist
> …
> -- fava relay should just send the event to fava-events directly and fava-events is the one that sends it to the event cache store -- I think this could all be simplified too but the part identified on problem 1, regardless of this other stuff, makes sense, we shouldn't be json-decoding the same thing twice …

2026-09-15 12:46, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. "Problem 1" was an agent's
finding that the relay path decoded an event's JSON twice.

> … or it could simply be Events::accept(event, source) …

2026-09-15 13:23, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`, answering an agent's claim that
a `Delivery` wrapper must stay because the relay URL is a real input fact.

> completely remove from everything anything related to nip-50 search; it's too early to support that …

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. *Adjacent* (relays,
subscriptions).

> … fava.publish(event_builder) -> goes into the publishing queue -- the event might be signed, might not be signed, regardless, it's literally the exact same code and the same structure and everything is the same
>
> there is no "pending_projection", there is no "shiould this publication be shown" -- that's always a YES!

2026-09-19 07:25, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. *Adjacent* (publications,
subscriptions).

> there is no special path for watch/query/count.... everything is the same! exceptions are ALWAYS a tell that you are overcomplicating things

2026-09-19 07:26, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> well simplify all this garbage, delete unneeded machinery -- don't leave shit behind openspec-propose

2026-09-19 07:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. An agent proposed one event
level that every admitted publication enters at once, with signing and acceptance updating that same
entry, and called the separate unsigned-publication machinery compensation; the user agreed and asked
for it to be simplified.

> the event verification when cache is false.... jesus christ, that's such a mundane detail, but sure, yes, it can check the cache to see if the event was already validated, but ffs, this is such an irrelevant detail...

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-subscriptions](subscriptions.md)
has the same message's other half). `cache: false` permits the initial input edge to consult prior
validation for the narrow external signed-duplicate comparison in A3. It grants neither historical
selection nor reduction support (A12, A26), and creates no downstream fava-events check. The
2026-10-12 correction below replaces the earlier reading that the flag also stops writes.

> whether a relay eose's before the cache serves the event it had it doesn't matter, an event comes in from some source, most likely the cache since it would be way faster, if the relay sends a different event with a higher created_at on the same coordinate then a replaced event is issued to the observer. This is pretty obvious; there is no "composed read finish" -- events are just streamed into the observer as they arrive.

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-subscriptions](subscriptions.md)
has the same message). Observers receive ordinary source observations and coordinate replacements
as they arrive. Matching and selection still determine their results; a relay's EOSE does not finish
the observer or impose a composed completion gate across the sources.

> I don't like the `VerifiedEvent` type; why does it need to carry in the symbol that it was Verified? what if I want, in the future (which I will) to not verify the sig of all incoming events but instead only sample sig on a per-relay basis (NDK does this) -- let's avoid the "Verified" part in the symbol name.
>
> Stuff like "cache's sae takes VerifiedEvent so an unsigned body cannot be stored"... this is enforcing business logic at the type-level; just let the cache decide its own business logic instead of, in a roundabout-way, coupling business logic that's local to the cache, within the type. It's the cache's role to decide what qualifies as an event it should cache. For example the event cache should also not store ephemeral events; does that mean that you will want to make the type instead of VerifiedEvent make it VerifiedEventThatIsNotEphemeral? No, that would be ridiculous.
>
> no, our own signer's signature shouldn't be checked! you keep trying to add WAY more pre-emptive checks across boundaries that needed! you should ALWAYS default to LESS checks, err on the side of NOT checking things rather than on pre-emptive checking/validating things. Even checking the distinction between `finalized` and `new` and `restored` in the VerifiedEvent type is kinda of obtuse: we have a nostr event, that's it, we don't need to check it hashes to the right id... whatever ingested it has already done the checks if it was pertinent to do so -- we don't need to relitigate ids all the time.
>
> Similarly, I trired to undertsand what EventRecord's types are for, the "imported", "claims", "sources", "intended" -- all this stuff seems so insanely complicated I honestly don't even understand it, but it surely looks insanely complicated.
>
> I see some references to some "imported" concept? I have no idea what that means; is it about an app like importing an export of events or something? Not sure what it is but sounds completely hallucinated.
>
> 2.2's Origin, Source, Local... all this stuff seems too complicated to me too; so you're saying we have an Origin.Relay(url) which becomes Source::Relay(url) when we have successfully published to a relay? This is so complicated; why do we even have a `Source` type? all this is so overengineered! What requirements are all these types and machinery there to support? Because I would imagine that if it's there to support "where will this event will be published, where has it been seen?" can't we have like a method on event record event record like
>
> eventRecord.relays() which provides something like { seenAt?: timestamp or null (time at which it has been seen, null means it's intended to be sent there but hasn't been published yet), contributionId: ContributionId}.
>
> I don't know what this ContributionId is, I guess that's how you are naming a publication intent? sounds like a bad name, but not sure what it is and only adding here as a random guess.
>
> seen means = either because it was served by the relay as a response to a REQ or because the relay OK=true when we published there, whatever, that's just a part of fava saying "yo, relay1 just reported event 1").

2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. `VerifiedEvent`,
`EventRecord` and `Source` already exist on master (A3-A5), but their existence does not
approve them: the ruling challenges the shared model, including the `VerifiedEvent` name.
`finalized` and `restored` as added constructors on `VerifiedEvent`, a `Body`/`Body::Unsigned` type,
`EventRecord`'s `imported` and `claims` fields, and an `Origin` type distinct from `Source`, are an
unapproved draft's own additions, not requirements. "Imported" names nothing the user asked for or
recognizes; master already handles a locally supplied event using `Source::Local` (A21), without
an import/export feature. That history does not require keeping the enum in the replacement.
Checking our own signer's own produced signature is explicitly excluded ([fava-signer](signer.md)
A6, [fava-publications](publications.md) A8). The
cache deciding on its own, without a type enforcing it, what it will and will not store already
holds for ephemeral events ([fava-event-store](event-store.md)); the same should hold for any future
unsigned-event exclusion, i.e. plainly, not through a type that bakes the business logic in.

Idea, not settled: a method returning, per relay, whether/when an event was seen there, and the
identity of whatever local publish intent put it there. Field names, the `timestamp`/`null` shape
and `ContributionId` are the user's own illustrative example, not chosen syntax; the user explicitly
does not know what a `ContributionId` would be and offers it only as a guess at the same draft's
vocabulary, not as an approved type.

> "the receiving edge owns any checks" meaning the thing that received an event from some fucking
> place decides what it needs to do to check if the event should be sent into the rest of the system,
> NOT that fucking observers would validate fucking events.

2026-10-10, current conversation. This settles the correction above: fava-events is not the receiving
edge's validation machinery. A relay receiver and a locally built event were examples, not an API
or crate-placement decision.

> so fava-events grew an entire "Feed" concept and supporting machinery which only purpose is for
> the event cache store to read and see what it needs to store? that sounds pretty stupid

> ok, how do you propose this works then now? did ypu update the pad?

2026-10-10, current conversation; exact UTC time and session attribution unavailable. The
first question rejects treating a Feed built only for cache writes as settled. The second asks for
a replacement proposal and whether the Pad was updated; neither approves a channel, API signature
or replacement mechanism (A27).

> that's wrong, publications cache:off means nothing, cache:off just means "don't read from the cache" -- if an event is correctly published to a relay, even with cache:off in the scope, the event should be added to the cache.
>
> in that example both an observer and the cache should have version 3 (once the event is published to a relay).
>
> I'm getting the impression that we abstracted the event cache from the fava-events too much into this "source", and while I think its good that it's largely irrelevant whether an event is coming from the publications thing or from the cache from an implementation perspective, we might have left simplification opportunities on the table wrt to the fava-events crate handling and knowing there's (perhaps) an event cache, and, for example, fava-events could compute if the incoming event is useful (i.e. it's not an older version of an event we have a better version of)

2026-10-12, current conversation. The first two paragraphs replace the cache-off write
exclusion. The last paragraph is a proposed simplification direction: it approves neither an
optional-cache API nor a replacement mechanism.

> no errors surface anywhere on queries, observer, etc, nothing like that; only whatever mechanism exists to stats and status of the cache surface errors; but queries and stuff like that just returns empty when there are errors on the event cache
>
> KISS

Current conversation; exact timestamp/session provenance is unavailable. A cache IO failure supplies
empty cache data and leaves fava-events' direct data usable. It does not add a
query or observation error channel.

> 1. is RelayFact really needed? the intended bool is kinda redundant; if it's in the EventRecord as a relay and has a observed_at of null, then obviously that means it is inteded to be published, isn't it?
> 2. this `Report` thing is kind of a clusterfuck imo:
> * Intended -> not needed, just call passing the event, the relay and observed_at: null, when it is accepted call again with observed_at: now()
> * Observed -> why? the publisher does have the event, so it doesn't need to just send the id, otherwise, for example, if this is the first time the event is stored by the cache and all we're giving it is the id then the event cache won't have the event to keep it even though it knows the event is in some relay and that the event should be stored! absurd!

2026-10-12, current conversation. Relay information accompanies the full event; a listed relay without an
observation time expresses intention. This rejects the redundant bool and id-only forms without
approving an entire replacement API. The "no time means intended" part is replaced for the cache by
the 2026-10-23 answer below (A51). The 2026-11-09 approval adds separate in-memory intended
associations (A59), not the earlier timestamp encoding.

> … my question is: $wtf does add_source even exist? the event cache and publications as sources of events are known... so why have it as this runtime thing that's added at any random time? this seems unnecessary flexibility

2026-10-16 12:10, Codex session `01a1449d-0b92-7c62-99df-2a257ea22b1c`. The user challenged
runtime source registration as unnecessary flexibility; the current adopted removal plan below
settles the bounded implementation.

> and what on fucking earth is "AttachedIndex" what the hell is all this garbage??!?!

2026-10-16 12:10, Codex session `01a1449d-0b92-7c62-99df-2a257ea22b1c`. The user challenged
the arbitrary attached-index example.

> Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-17, current conversation. The user supplied the plan "Remove separate ephemeral-event
handling" and explicitly authorized it as intent. Its ordinary-record semantics replace the prior
occurrence-only decisions; the supplied plan is not a recovered quotation from the earlier user.

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-17, current conversation. The user adopted the supplied "Remove runtime event-source
registration" plan. It removes arbitrary runtime source attachment while preserving the optional
constructor cache, ordinary incoming records and existing selection behavior. This records the
current authorization rather than attributing the agent's plan text to the earlier user.

> … Let's just keep it to sync version for now, if we want to explore mspc will do it later. …

2026-10-17 10:45 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Chooses
synchronous producer input for the current design, leaving the channel alternative for later.

> 1. yes, I mispoke there; changes go to fava-observations …

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Corrects
the proposed event-change destination.

> … when seeding, fava-observations asks fava-events for events matching the requested filter, fava-events retrieves from the event cache and the publications. … Yes, fava-observations can own the last matching and final selection. KISS; none of this needs to be 100% perfect: simplicity is preferrable.

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Confirms the owner split and backfill path; replaces
fava-events' earlier ownership of observations and combined final selection. The complete matching
and exact-ID direction is quoted in [fava-observations](observations.md).

> the event cache should never ever ever store ANY ephemeral events, there's no need at all to
> have any code other nooping when it receives a "save this event to the cache" (i.e. check if
> it's ephemeral, if it is, skip it)
>
> remove the unused time machinery

2026-10-19, current conversation ([fava-event-store](event-store.md) carries the same message).
*Adjacent* (event store): ephemeral records keep using the ordinary admission, selection and
snapshot path (A36) and keep being delivered live through the ordinary output callback; only the
cache write is excluded, and it is excluded before any backend sees the record, not after. The
second line removes `Clock`/`SystemClock`/`ManualClock` from `fava-event-model`; `fava-events`
never took one (A23).

> ok, this is fairly absurd. This EventFacts should probbly not exist. This can be simplified AND optimized.
>
> the question is, an event arrives to fava-events: what does it mean for event state? we don't know until we know how this affects the cache, but moving the logic to the cache is too heavy; the cache should remain mostly responsible for read/write/load/save.
>
> how about:
>
> 1. fava-events receives an event, it starts processing it but doesn't block its caller (i.e. fava-relays or fava-publications continue executing)
> 2. in some way (async, or a queue or whateve is simplest/good-performance) processes those events, meaning that it checks from the cache:
>
> * for replaceable events -> what's the best known version of this coordinate (the event cache adapter might keep an LRU to make these checks fast and synchronous)
> * for delete events -> retrieve the tagged events from the cache, if found, determine and apply deletions, the event cache is told "mark event id x" deleted (i.e. the event cache doesn't re-apply deletion logic based on an incoming deletion event; it's told "event x is now deleted"), …
>
> … this lru thing is just one idea, maybe not a good one, but we need to do this kind of check of "has this event been deleted?" in a careful way since we need to apply this to every incoming event, 99.9999999% of events are not deleted, and we need to be pragmatic in this check; it would be totally acceptable for example, for a deleted event that we've seen its deletion befoe we've seen what was deleted, to even show up in an observation momentarily, it wouldn't be ideal, but what I'm saying is that optimizing for not adding crazy performance implications or lag to apps is more critical than a false negative every once in a while.

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Reopens the 2026-10-17 synchronous-input choice. This is an exploration of a
simpler ingestion path, not approval of a queue, async interface, LRU or shortened key.
The complete message, including both arrival-order examples, is in the ledger's fava-events entry.

> the other thing I was thinking is that we shouldn't check "does the event cache have this event"; we should just tell the event cache "this event exists" and when it comes from different relays it doesn't matter, and maybe the event cache can keep like some kind of high performance thing where it keeps track of all relays it's ever seen and gives them some sequential number or something and we just add on the event cache "event id x has been seen on relay x" or something like that, but fava-events shouldn't need to know apriori "in which elays has this event been seen?" before sending it to the event cache, it just always sends it to the cache and the cache might track it in some table or something

2026-10-19, same session, next message. fava-events should submit events and event–relay associations without
first loading the prior event or relay history for that purpose. Relay numbering and table layout
are illustrative, not chosen mechanisms. [fava-event-store](event-store.md) carries the same direction.

> yeah, no, of course that needs to be heavily optimized, that's what I was saying, that a false negative is preferrable to that performance impact you are describing; so the question is what optimizations do we put in place to make that as fast as possible; some of the things I've described earlier like the deleted keys, the lru of coordinates for best-known replaceable events, all that is stuff I'm proposing to make this optimized, but what I want from you is to riff on them, explore, propose, think, research, etc etc and give me your proposals of how to make this pragmatically optimized

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Clarifies the priority of fast ingestion over occasional deletion-check false
negatives and asks for proposals. The mechanisms remain exploratory (A39).

> right, where we saw the event is added in a different table, right? good, the event doesn't need to "update its timestamp", not sure why that would be the case we say "event id X arrived" -- the timestamp (created_at) doesn't change; the event id hashes it.
>
> about the batches; sure, sqlite recommends grouping writes... that sounds good, but that 100% sounds like something the specific sqlite cache adapter cares about; fava-events shouldn't be designed because ONE specific adapter's database engine prefers batches... not that fava-events shouldn't work in chunks/batches, but the reasoning to make fava-events work that way can't be because sqlite prefers that.

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Corrects an agent's timestamp wording: another arrival adds an event–relay association, not a new
`created_at`. Write batching belongs to fava-event-store-sqlite and cannot justify fava-events' processing
shape. fava-events batching remains possible; no processing mechanism is selected by this correction.

> "the time it was observed on a relay" would not go on the events table; it would go on the table that keeps events<>relays, right?
>
> "Events has a separate possible reason to process chunks: several arrivals may affect the same observation" => sounds like that 's a reason for fava-observations to work in chunks
>
> "Seeing unsaved updates is necessary. Searching the queue isn’t. The cache should index pending state by event ID and coordinate" => Agreed
>
> … "and sightings separately" -> yes, different table, but for the love of god don't call it "sightings" -- sounds like its from X-Files.

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Observation-oriented chunking belongs to fava-observations; it cannot justify fava-events
batching. The cache indexes its pending state and keeps relay observation time on the event–relay
association. These owner constraints are settled; the overall ingestion mechanism remains open.

> update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Authorizes target documentation, not Rust implementation. The nonblocking producer
outcome and owner corrections above govern the target; A40 chooses a mechanism separately.

> the readmes dont follow the guideline I want -- rewrite the fava-events readme following $write-readme -- ensure the readme.md reflects what we are targeting, not what it currently is; write assuming the proposal we're working with has already been fully landed.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. The README describes the completed target for consumers; implementation status and
the provenance of design choices remain in this spec rather than its consumer-facing narrative.

> why do you keep calling fava-events "Events"? use the fucking crate name!!!!

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Prose names the crate `fava-events`; literal Rust identifiers retain their spelling.
The later naming correction below applies everywhere, replacing the agent's earlier
README-only interpretation. This changes narrative naming, not the Rust API or design.

> … does this crate know about the different cache adapters that exist or might exist in the code? if it doesn't know about something in the code then it shouldn't be mentioned in the readme!

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Rejects concrete-adapter recommendations in the crate README.

> "Connect it to
>   Observations to drive live views"
>
>
> same bullshit.... why is this readme telling the reader what to do with it and what to connect it to??!?!??!

2026-10-20, same session, next message. The README documents `fava-events`' own inputs, state,
decisions and outputs; it does not prescribe application wiring or describe unknown consumers.
The supplied cache, output callback and backfill function are described by their direct contracts.
The ledger records both complete corrections. These change README scope, not product ownership.

> your changes still literally include mentioning other crates... "fava-observations  uses its
>   changes to maintain filtered views"
>
>
> why the fuck is that in this readme??!?!??!!

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. The same owning-contract correction applies to the README opening.

> $write-readme ok, update it

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Authorizes the agreed owning-contract rewrite using the updated `write-readme`
guidance: positive subject behavior and actual callback consumption, without wider assembly
guidance or invented interfaces. Product ownership and target decisions remain unchanged.

> I think something more like:
>
> fava-events receives incoming events from different sources and reconciles the internal state of events that will flow through the system. It's reponsible for:
>
> * replaceable event best-version
> * deduping
> * hydrating relays where each event was seen and when
> * deletiong and expiration
>
>
> if this is accurate and correct; update the readme accordingly

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. The opening uses the requested concise responsibility list. Its duplicate/relay
wording means same-ID contributions and associations supplied with arrivals; additive storage
merging remains cache-owned (A41), rather than introducing an internal event store or history read.

> also, did you apply the fixes that you were supposed to apply to the fava-eevents readme we agreed on later??? I still see some descriptions of what other crates do within the fava-events crate that don't belong there at all -- did you apply $write-readme or what?

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Applies the owning-contract correction to every README section. A directly known
interface can be described through what `fava-events` supplies and receives; this does not make
the dependency's internal operations part of the crate's README subject.

### Replacement terminology

> … The canonical term is "replaced" …

2026-10-20, current conversation; exact UTC time and session attribution unavailable. Applies
throughout repository code and documentation: `EventChange.replaced`, `replaces(candidate, held)`,
and replacement prose use the canonical wording. Historical quotations use bracketed editorial
substitutions where necessary to apply this correction without presenting changed words as verbatim.

### Callback event field

> rename "record" to "event"

2026-10-21, current conversation; exact UTC time and session attribution unavailable. The
`EventChange` callback payload field is `event: Option<EventWithRelays>` (it was `Option<EventRecord>`
when asked; A51). This is a field rename;
the payload type and new-event, same-ID-update and expiry-only behavior remain unchanged.

### Actual crate names

> well fucking fix the naming FUCKING EVERYWHERE YOU FUCKING PIECE OF SHIT -- things should be referred to by their actual fucking name consistently!!!!

2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC message time
unavailable. Crates use their actual names in prose, headings, links, diagrams and agent work.
This applies throughout the repository and explanations, extending the earlier README-only
interpretation. Actual Rust identifiers and verbatim user quotations retain their spelling.

### Broad explanation of processing

> ok, update it; and do add the high level explanation of how the internal works to have a very broad understanding -- and update the skill to include this type of explanation

2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC message time
unavailable. Authorizes the reviewed README clarification of output and new arrivals, plus a broad
explanation of how processing produces those changes. The README continues to describe the target
design as landed; this does not authorize implementing the processing worker. The general writing
instruction is also recorded in [Miscellaneous](misc.md#broad-readme-explanations).

### Query responsibility and scope correction

> yes, agreed with all the out of scope findings:
>
> this needs proper fixing, not just removing the terms.

> you are supposed to fixed nouns and knowledge that leaked into fava-events; why the fuck are you proposing a complete redesign of the boundaries and responsibilities of fucking fava-events?????!!

> stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

> Implement the plan.

2026-10-20, current Codex conversation; exact UTC times and session identifier unavailable.
The last instruction authorizes the narrowed query/knowledge correction, not a new worker,
metadata exchange or observation boundary. The assembly role called `fava-core` in the quote is
the existing fava crate. A42 records approved implementation details.

### Type rename

> rename "Events" to FavaEvents -- commit the change

2026-10-21, current Codex conversation; exact session and time unavailable. The Rust type
`fava_events::Events` is now `fava_events::FavaEvents`. This renames the type only; behavior is
unchanged.

### Fixed query sources and silent publication loading

> don't try to fucking add YAGNI bullshit, if there's an unpublished deletion deleting something and the query received doesn't query for the deletion then the deletion doesn't load and the "deleted event" still shows up. Don't fucking optimize so early!

2026-10-21, Codex session `01a158aa-6037-73b3-b9e8-5d2c70cd8ccf`; exact message time unavailable.
Publication records participate in relationship resolution before caller filtering; loading is
not a new event arrival.

> go ahead, both nonblock fava-events worker and replacing event facts -- do this via subagents; don't poll them, let them complete once they are done, I want to refine with you how fava-observations matches events with active observation filters; we need to ensure this is heavily optimized as this codepath will be hammered so we need some good clever optimizations, not just naively match what can be potential thousands of events per second (at bursts) coming in on the wire from relays with potentially hundreds/thousands of observers with different filters

2026-10-21, current Codex conversation; exact UTC time and session attribution unavailable.
Authorizes the worker and targeted-metadata replacement, not a new observation filter index.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

> "relay facts" is another stupid fucking bullshit term

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The wording correction and illustrative event shape are recorded in
[Product](product.md#event-terminology).

### Timestamp-free observation inputs

> "Same body with a newer relay timestamp" => why on fuicking earth would fava-observations CARE about relay timestamp? fava-observerations should not even receive that information; it's something that *might* be useful for the event cache store to keep, and that's even maybe not that useful, but certainly it's not fucking something that the observations need to know/care about

2026-10-22, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. This constrains both change delivery and observation backfill queries.

> 1. finish cleaning up CacheReads and anything else that still needs updating/cleaning up

2026-10-23, current Codex conversation; exact UTC message time unavailable. The cache no longer
exposes a selection result; fava-events owns the timestamp-free query result described in A46.

### Resolved change messages

> "fava-events receives events and sends the events to fava-observations, if that event
> replaces an event it adds the `replaces: [ "event1" ]`, if it deletes it it adds `deletes: [ "event1" ]`."

> "why is "deletions" even a thing in "EventChange"? the whole point of fava-events is to make sense of things; what's the point of sending the deeltions that the incoming event is claiming?"

> "fava-observations shouldn't look/care about a created_at coordinate and deletions, that's
> something fava-events should own completely"

> "yes, the superseded: true would be necessary so that querying via ids filter would work when
> querying for something that's older; yeah, good addition; observations that don't use ids filter
> should ignore those messages then"

> "if fava-events says "delete coordinate x" is because it knows that coordinate x is currently event id xxx and it already checked that the deletion event is newer than the event id xxx."

> "whatever is easiest/most-straightforward should be what we do, we can always revisit later to be more correct"

2026-10-23, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`, forked side conversation
(agent "what's Selection.held?"): the `superseded: true` and "own completely" quotes at 11:46
UTC and 12:00, the "whatever is easiest" quote at 12:38 (all sent mid-turn). Recorded as A47.

### One copy of each event, looked up through fava-events

> "the consumer would directly manage retrieving the event object directly with something like fava.event(<event-id>) which would retrieve the object via fava-events and thus fava-events is able to know all the events that are currently in memory anywhere"

> "sounds good about the alternative you propose for fava.event() lookup."

> "I think they should keep the event id, but I'm not sure; the "the cache evicted" scenario is a corner case that's not worth it unless we prove it's a problem"

2026-10-23, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`: the first quote at 11:46
UTC and the second at 12:00 in the forked side conversation (mid-turn), the third at 15:32 in the
main session. Recorded as A50.

### The query is the cache's query

> "I said a million times I didn't want crates to "distrust" what another crate gave them and
> doing all these fucking "rechecks", "revalidations"....!!!"

> "the cache is expected to send only the latest known event, the only possible reconciliation
> there could be would be if the cache sends one and the publications sends another one ... the
> cache is expected to resolve this on its own."

> alice publishes event 1
> immediately goes in the event cache with relays = [] -> this is what makes event 1 show up on the observations that match it
> the event starts being published to relay 1
> meanwhile alice stops the publishing of event 1, fava-events tells this stoppage to the event cache: the event cache sees event 1 is on 0 relays: hard deletes it -> observers are notified to remove event 1
> relay 1 confirms that it was published; fava-events is told "event 1 was seen on relay 1" -> fava-events tells observers and the event cache about the incoming event, as normal, it shows up in observers that match its fitler; event cache adds event 1 to the cache and associate it with relay1.

2026-10-23, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`: the first quote at 12:58
UTC, the second at 15:15, the flow at 15:27 (the last two sent mid-turn). The flow overturns the 2026-09-07 ruling that an unpublished event does not belong in the event cache
([fava-publications](publications.md)). Recorded as A48 and A49.

> "a false negative is preferrable to that performance impact"

2026-10-19 (see `docs/EXPLICIT_REQUIREMENTS.md`). A49 applies it to a stopped coordinate deletion.

### One change type, and the relays the cache keeps

> one type, fold it

2026-10-23 19:41, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`. Folds `CacheWrite`
into `EventChange` (A51).

> … why? we should not persist the "inteded for relay x" on the cache; on the event cache we only associate event<>relay with where it was published ("EVENT" responds with OK=true) or seen (i.e. event returned on a REQ).
>
> fava-publications keeps its own list of "publication x is intended to go to relays x,y,z" and that's how an app can tell "to which relays will this publication be sent to?"
>
> I don't think there's much use to keeping "at what timestamp did we know relay x saw event y?"; not that I oppose keeping it, but it's not a requirement at all

2026-10-23 19:57, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`. The message opens by
quoting the agent's "Dropping the times still leaves a per-relay "confirmed or only intended"
flag." Replaces the 2026-10-12
"observed_at: null means intended" ruling for the cache (A51).

### Limits, relay admission and expiry in the cache's query

> the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.

> an explicit limit wins over a hard cap

> the limit should not be applied by fava-observation, it should be applied by the event cache store instead of by the consumer of it

> it's ok for the event cache to return less on these cases; doesn't need to be perfect -- it should not send invalid events that don't match because of expiration/wrong relays, but the event cache's query is not a hard guarantee that if you ask for x and you get < x that there are no more events. that said, yes, event cache should not return expired events (the cache could be told when an event has expired fairly simply and just delete it, couldn't it?), and yes, the event cache should be told the relays, but the event cache sqlite adapter shouldn't do an expensive join; it should simply return less events.

2026-10-28, Claude Code session; exact UTC times and session identifier unavailable. Recorded as
[fava-event-store](event-store.md) A49; the observation side is [fava-observations](observations.md)
A13–A15.

### A known event id loads the held event

> so when an event id comes in and we already know that event id we should instead load the event from the cache, right?

> definitely when we check the event cache for "do you have event id x" it should load the actual event instead of dropping it

Claude Code session; exact date and session identifier unavailable. Recorded as A54. It changes
the 2026-09-14 "only verify a new event" ruling quoted above: knowing an id no longer lets the
arrival's own body through.

### Batching the worker's work

> would it make sense to turn the work the worker does on fava-events' accept into batches? instead of one-by-one into loading everything that is currently waiting to be processed

2026-11-01. A question, not a request to build. Answered
by A55 and A56 with measurements. It is read together with the 2026-10-19 ruling above that
SQLite's preference for grouped writes cannot justify fava-events' processing shape.

### Signature comparison

> "Signature comparison" => we can just compare the string of the validated event, right?
>
> i.e. first time we see an event id we validate it's sig, second time we see the same event id we compare that the string matches

2026-11-01, Claude Code session `467915fe-4232-47ca-a9ab-07130e65d4b1`. Recorded in A54: a held
signed copy stands in only for an arrival with an equal signature; any other copy is skipped.

### Relay-specific current versions

> Preserve each relay’s version

> let's agree on what the right design for that fix is; don't yolo/hack it

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The first answers the same-author/kind/d case, t1 only on relay A and newer t2 only
on B: an A-only read must retain A's version. Ordinary unscoped reads remain globally current.
The second requires agreement on the generic replacement design before implementation;
selection for a read restricted to several relays is not yet settled. `fava-events` remains the
owner of resolved replacement, deletion and expiry facts ([Protocols](protocols.md) A17).

> lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message time
unavailable. Temporarily defers preserving relay-specific metadata versions. The generic design
is retained in [Deferred relay-specific current versions](../notes/relay-specific-current-versions.md);
`fava-events` replacement remains unchanged. Literal last arrival is not equivalent to its
`created_at`/event-ID ranking; the temporary metadata-view winner was then clarified below
([Protocols](protocols.md) A17).

> latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

> not the coordinate itself... the filter...

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The immediate correction changes "coordinate" to "filter". The user chooses latest
`created_at` through ordinary filtered queries and generic event selection/order. The protocol
crate does not own version ranking. Generic replacement remains unchanged; the per-relay
proposal remains deferred ([Protocols](protocols.md) A17).

### Optimistic reads restricted to relays

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
unavailable. Approves separate temporary intended-relay associations in the shared cache;
[fava-event-store](event-store.md#optimistic-reads-restricted-to-relays) quotes the full request.
The common event input carries the event, and ordered intention updates supply current
destinations. This changes A51's confirmation-only read consequence, not confirmed provenance.

### Resolved deletion markers

> ok, implement the plan using whatever speckkit command is needed

2026-11-25 12:23, Codex session `01a21265-d90a-7800-ab5b-895af0b56847`. Authorizes the
[plan](../../specs/003-fava-event-deletion-markers/plan.md) for explicit markers under the
existing “one type, fold it” ruling. A60 records the Rust interface.

### Hard-deleted replacements, shared rules, and fallible queries (2026-12-03)

> let's just delete them -- we can revisit how to make the restoration of older versions work, but that's very much YAGNI compared to all this stuff youre pointing to

2026-12-03, current session (exact UTC time unavailable). *Adjacent*
([fava-event-store](event-store.md) A56): replaced versions are hard-deleted from storage,
`EventCache::versions` and `stop`'s `restored` parameter are removed, and same-session cancellation
of an unconfirmed local replaceable edit uses lightweight in-memory rollback inside `fava-events`
(A61).

> yeah, a reading error can return a result; sounds better for clients too, right?

2026-12-03, current session (exact UTC time unavailable). *Adjacent*
([fava-event-store](event-store.md) A56): `FavaEvents::query` returns
`Result<Vec<EventWithRelays>, CacheError>` and worker operations handle `Err(CacheError)` honestly
instead of pretending absence (A61).

## Assumptions

- A61. **Explicit `VerifyTrust`, shared `fava-event-model::rules`, private `Worker.displaced`, and
  `Result` queries (2026-12-03; updates A48, A49, A51, A52, A54, A60).**
  - **Explicit verification trust (removing empty-relays bypass)**: `fava-event-model::rules`
    defines `VerifyTrust::{Untrusted, TrustedLocal}`. `FavaEvents::accept` and
    `FavaEvents::event_callback()` always verify with `VerifyTrust::Untrusted`, even when
    `record.relays.is_empty()`. `FavaEvents::accept_local` and `FavaEvents::local_event_callback()`
    opt into `VerifyTrust::TrustedLocal` for local/unsigned client drafts (`fava` wires
    `publications.on_event(events.local_event_callback())`, leaving `EventInput` untouched).
  - **Shared rule and deletion delegation**: `fava-events` delegates verification, NIP-09 deletion
    target extraction (with replaceable `a`-tag identifier normalization and regular/ephemeral
    filtering), replacement ranking (`supersedes`), and lifecycle gating (`check_lifecycle_gate`,
    `AdmissionOutcome`) to `fava-event-model::rules`, and delegates cache deletion target lookup to
    `fava-event-store::resolve_deletions` (checking the live interner map first for `e` targets).
    Superseded older arrivals are not written to storage.
  - **Private same-session V1 rollback (`Worker.displaced`)**: Because `fava-event-store` now
    hard-deletes `change.replaces` and removed `EventCache::versions` and `stop`'s `restored`
    parameter ([fava-event-store](event-store.md) A56), `Worker` keeps a private in-memory
    `displaced: HashMap<Coordinate, EventWithRelays>`:
    - When an unconfirmed local draft V2 (`relays.is_empty()`) replaces a confirmed V1
      (`!relays.is_empty()`) and no backup exists for that coordinate, `Worker` stashes V1 before
      `cache.write` hard-deletes it.
    - Any subsequent confirmed non-superseded arrival for that coordinate drops the stashed V1
      immediately.
    - When `Worker::stop(V2.id)` cancels an unconfirmed current V2 in the same session, it calls
      `cache.stop(&v2, &unmark)`, pops `displaced.remove(&coordinate)` (skipping if expired or
      deleted), re-inserts V1 via `cache.write`, and emits one `EventChange { event: Some(V1), deletes: vec![V2.id], .. }`.
      After process restart the map is empty, so stopping V2 clears the coordinate cleanly for the
      next relay fetch.
  - **Fallible `query` and honest `CacheError` handling**:
    `FavaEvents::query(filters, admitted_relays) -> Result<Vec<EventWithRelays>, CacheError>`
    forwards `EventCache::query` errors directly. Inside the worker, on `Err(CacheError)`:
    `accept` drops the arrival and returns `None` without writing or emitting; `stop` aborts
    without deleting or emitting; and `intended` skips emitting.

- A60. **Resolved deletion markers (2026-11-25, implementation design).** fava-events
  interprets a deletion's tags and uses the same resolved `DeletionTarget` values to choose
  held removals and supply `EventChange.mark_deleted`. `deletes` remains the IDs to remove
  now. Markers also cover targets that arrive later. On an eligible stop, fava-events supplies
  the targets to unmark to the existing stop operation. The shared types remain in
  `fava-event-model` and the parser is private to `fava-events`. The cache applies supplied
  values under [fava-event-store](event-store.md) A55. Observations apply the resolved
  event changes.

- A59. **Ordered intended-relay updates (2026-11-09, user-approved design).** fava-events
  forwards complete intended-relay sets from fava-publications to the shared cache on the same
  worker as event arrivals and stops. It owns neither the plans nor another searchable copy.
  A changed set re-evaluates that event's live admission using its confirmed and intended
  relays; an empty set can withdraw exclusive membership without deleting a confirmed event.
  `EventWithRelays` continues to report only relays that accepted or showed the event.
  Queries remain the cache's query (A48). Recovery initializes unfinished loaded publications
  and their current intentions through this input before ordinary delivery resumes. Global
  coordinate replacement stays unchanged (A58).

- A58. **Deferred: relay-specific current selection (2026-11-09).** The later user ruling
  above defers the earlier A-only metadata requirement for now. Global coordinate selection
  and existing source admission remain unchanged. The independently reviewed alternative is
  retained in [Deferred relay-specific current versions](../notes/relay-specific-current-versions.md),
  rather than implemented through a protocol-local replacement engine.

- A51. **`CacheWrite` is folded into `EventChange` (2026-10-23); intended admission extended
  by A59 and marker inputs by A60.** `EventRecord` is deleted; `EventWithRelays`
  (`event: Arc<Event>`, `relays: BTreeSet<RelayUrl>`) is the one event-plus-relays type for
  arrivals, the cache and the change message.
  - fava-events sends one resolved `EventChange` to `EventCache::write(&change)` and then to
    fava-observations. The cache stores `change.event` (skipped if ephemeral) and unions its
    relays, derives the current coordinate pointer through `pointer(change)`, applies
    `change.mark_deleted` and hard-deletes `change.deletes`.
  - An undone publication is `EventCache::stop(&stopped, restored, &unmark)`: the row is
    hard-deleted, the supplied markers are removed, and the coordinate pointer moves to
    `restored` (or is cleared) only if it names `stopped.id`. The conditional is
    `if_current` in the pending overlay and `WHERE latest_id = ?` in SQLite.
  - A relay is linked to an event only when it accepted it (`OK` true) or returned it on a REQ.
    The physical cache stores no times or intended relay rows: `event_relays` has no
    `observed_at`. fava-publications owns intended relays in `targets` and supplies their current
    projection to the logical cache (A59). The 2026-10-12
    "no time means intended" ruling no longer reaches the cache, and a cache with no times narrows
    the earlier "might be useful for the event cache store to keep" of the observations ruling.
  - An expired arrival is dropped like an already-deleted one: nothing is written and nothing is
    emitted (before, it kept its effects, A35 and A47; that was an agent decision, not the user's).
  - The zero-relay stop check stays in fava-events (`held.relays.is_empty()`), though the
    2026-10-23 flow above puts it in the cache: cache writes return nothing, and fava-events needs
    the outcome to emit `deletes` and the restored version. Stop restore skips expired versions
    while searching, passes the stopped event it already read, and calls `cache.stop`.
  - Relay-restricted reads also admit current intended destinations through A59. The
    2026-10-23 confirmation-only consequence is superseded by the 2026-11-09 approval.

- A50. **One live copy of each event (2026-10-23, user-agreed design; implemented).**
  User: "the consumer would directly manage retrieving the event object directly with something
  like fava.event(<event-id>) which would retrieve the object via fava-events and thus fava-events
  is able to know all the events that are currently in memory anywhere". The agent's counter-
  proposal, accepted ("sounds good about the alternative you propose for fava.event() lookup"):
  `FavaEvents` keeps a map from event ID to `Weak<Event>`. Arrivals, stop restorations and
  `query` results all pass through it, so an event alive anywhere is returned as the same `Arc`
  and only a missing one is taken from the cache. A signed arrival replaces a live unsigned
  entry; an unsigned arrival for a live signed event gets the signed copy. The map holds nothing
  alive, needs no register or unregister protocol, and is swept of dead entries when it has
  doubled since the last sweep. `FavaEvents::event(id)` reads only this map; it is the by-ID
  getter, not a second path. fava-observations uses it to rematch held IDs the backfill did not
  return ([fava-observations](observations.md) A14–A15). An `e` deletion target is looked up in
  this map before the cache, so a target the cache evicted, or never stored because it is
  ephemeral, is still author-checked and deleted while some holder has it.

- A49. **Stopping an unfinished publication undoes it (2026-10-23, user-agreed flow; implemented).**
  `FavaPublications::stop` calls the callback installed with `FavaPublications::on_stop` with the
  event ID, instead of re-emitting the record. The facade wires it to `FavaEvents::stop_callback()`,
  which queues the ID on the same worker as the records, so a stop is ordered after the arrivals
  before it. The worker then applies this rule:
  - The cached event has any relay: nothing happens. A relay accepted or showed the event, so it
    is a real event. An event the cache no longer holds: nothing happens.
  - Otherwise the row is hard-deleted (`EventCache::stop`) and observers get `deletes: [id]`.
  - A stopped deletion (kind 5): its markers go too. The worker supplies them to `stop`
    (A60). An ID marker is
    removed. A coordinate cutoff is cleared only when it equals the stopped deletion's
    `created_at`; a different value belongs to another deletion and stays. The deleted targets are
    not restored: their rows stay gone until a relay sends them again, which the removed markers no
    longer block. Two deletions that name the same target or set the same cutoff share one marker,
    so stopping one clears the other's effect (a missed deletion, accepted).
  - A stopped current version of a coordinate: the newest remaining stored version (replaced
    versions keep their rows, A48) that is newer than the coordinate's deletion cutoff and not
    expired becomes current again (the `restored` argument of `stop`), and the change carries it
    as `event` beside `deletes: [id]`, so observations that lost it to the replacement get it
    back. With none remaining the pointer is cleared, so an
    older version a relay sends afterwards is current, not `superseded`.
  - A relay accepting the event later arrives as an ordinary event (A47). fava-publications
    requests undo only when no other unfinished publication of that event remains (A59).
  - fava-publications emits a publication's events and its stop under the publication lock, so
    they reach fava-events in order. After the stop it emits the event only once a relay has
    accepted it: a late refusal, signature or route change does not bring the event back.

- A48. **`FavaEvents::query` is the cache query (2026-10-23, user-agreed design; implemented).**
  `FavaEvents::new(cache)` takes only the cache and `query(filters)` returns
  `Vec<EventWithRelays>` straight from `EventCache::query`. fava-events does not re-check what the
  cache returns and does not read fava-publications.
  - The cache owns version selection and deletion. A filter without `ids` gets only a coordinate's
    current version (the one its `latest` pointer names, which `fava-events` writes with every
    arrival); a filter naming an ID gets that exact stored version. A replaced version keeps its
    row, so `ids:[e1]` still returns e1 after a newer e2 replaced it, and after a coordinate
    deletion removed e2 (A47), matching what a live `ids:[e1]` observation holds. Removed events
    are hard-deleted when fava-events says so (`EventChange.deletes`), so the cache never returns a
    deleted event. A coordinate whose current row was removed has no current version: broad
    filters return nothing for it. A record whose coordinate has no pointer is returned by a broad
    filter only if it is newer than the coordinate's deletion cutoff: a version at or before the
    cutoff never is, pointer or not. An `ids` filter ignores the cutoff (a removed row is gone).
  - The cache also orders results (`created_at` descending, then ID ascending) and applies each
    filter's `limit`, which `select_records` did before. Relay admission and the
    default limit of 500 are the cache's too (2026-10-28, [fava-event-store](event-store.md) A49):
    `FavaEvents::query(filters, admitted_relays)` passes the relay set through.
  - fava-events registers deadlines for the events it returns; the cache drops expired events
    itself and deletes them (2026-10-28, [fava-event-store](event-store.md) A49), so
    `FavaEvents::query` filters nothing. A limit is counted before expired events are dropped, so
    a limited query can return fewer events. A deadline for an event the cache already deleted
    finds nothing to remove.
  - Deleted with the re-check: `decisions`, `QueryResult`, the publications merge and its
    read-failure fallback, `fava_event_model::select_records`, `DeletionTarget::applies` and
    `FavaPublications::query`. The test-harness oracle in fava-observations keeps its own copy of
    the selection rules.
  - Unfinished publications reach queries as ordinary cache contents: `publish` emits the record
    (`EventWithRelays` with no relays yet) through `event_callback`, and the worker writes every
    arrival to the cache. A59 extends startup assembly to initialize unfinished loaded
    publications and their current intentions before delivery, so recovery no longer depends on
    a later relay answer or signature update. LRU eviction can still drop one from reads.
  - Stopping an unconfirmed publication is A49. Not built here: the in-memory interning of events.
  - A42's combined sources, A43's fixed publication dependency and A46's `QueryResult` are
    replaced by this assumption.

- A47. **Resolved change message (2026-10-23, user-agreed design; implemented).**
  `EventChange { event: Option<EventWithRelays>, superseded: bool, replaces: Vec<EventId>,
  deletes: Vec<EventId> }` replaces `replaced`, `removed` and `deletions` (A44 and A46 are
  restated accordingly). fava-events resolves every relationship before sending. Receivers
  apply the supplied IDs and markers (A60).
  - An arrival that is already deleted (exact ID marker, or at or before its coordinate's deletion
    cutoff) is neither written nor emitted. An expired arrival is dropped the same way (A51; it
    used to keep its effects, A35).
  - A newer version of a coordinate carries `replaces: [previous current ID]`. An older version
    arriving after the current one is emitted with `superseded: true`.
  - `deletes` holds only IDs. An `e` target resolves when some holder has the target alive (A50)
    or the cache holds it, and its author matches the deletion's author. An `a` target resolves to the coordinate's current version ID
    when the deletion is not older than it. Older versions are not looked up, which departs from
    NIP-09's all-versions-up-to-the-deletion's-`created_at` rule for simplicity. The cutoff marker
    still rejects older versions arriving later. A due NIP-40 expiry is `deletes` with no event.
  - A target the cache has evicted and no holder has alive is not in `deletes`, so an observation
    keeps its ID (accepted corner case, replacing the former obligation to reach evicted holders).
  - A48 changes `FavaEvents::query`; A51 folds the cache write into this message.

- A46. **Timestamp-free projection (2026-10-22 agent API decision).**
  `fava_event_model::EventWithRelays` contains `event: Arc<Event>` and a set of relay URLs.
  `EventChange.event` carries this value; A47 defines the relationship fields.
  `FavaEvents::query` returns `Vec<EventWithRelays>` (A48 replaced the `QueryResult` wrapper that
  also carried `replaced` and `removed`). A51 removed the timestamped `EventRecord`: input, cache
  and change all carry `EventWithRelays`, so no projection is needed and none adds stored-history
  reads or a worker event-history index.

- A45. **Change callback installed after construction (2026-10-22).** `FavaEvents::new(cache)`
  takes no callback. `FavaEvents::on_change(callback)` installs it once for all clones
  (`OnceLock`, read by the worker); a second install panics. fava-observations installs it from
  `FavaObservations::new(events)` because it depends on fava-events to backfill (observations A5).
  No change can precede the install: nothing feeds events until the facade finishes assembly.
  This replaces A43's "installs ... the change callback once" for the constructor.

- A44. **Targeted event state (2026-10-21), implemented with the worker slice.**
  Compact `EventRank` and `CoordinateState` replace full winning events. `DeletionTarget`
  describes author-qualified IDs or same-author coordinate cutoffs interpreted by fava-events.
  Their effects reach observations only as the resolved IDs of A47. Storage
  exposes `latest(coordinate)` and `is_deleted(id, author)`; no broad event-facts lookup remains.
  A46 defines the timestamp-free `EventWithRelays`; fava-observations owns indexed active-filter matching
  ([fava-observations](observations.md)).

- A43. **Fixed read dependencies and silent loading (2026-10-21), implemented; the
  fava-publications dependency was removed by A48.** `FavaEvents::new` installs the cache once;
  A45 installs the change callback through `FavaEvents::on_change`. The shared processing input
  retains cache access and the worker sender; the worker owns the cache, change callback and
  expiry state. `event_callback()` retains that processing state alone, preserving producer
  lifetime. No new metadata interface is introduced.

- A42. **Scoped query correction (2026-10-20), replaced by A44–A46 and A48.**
  It had `FavaEvents::query` combine the event cache's and fava-publications' records before
  selecting with a shared pure selector in fava-event-model. A48 removes that merge and selector.
  fava only wires callbacks. Same-ID ingestion submits each arrival contribution without loading
  stored events/relays to premerge or suppress duplicates; the cache owns stored-data merging.
  Publication-source records survive cache metadata failure. These
  failure/signature details are approved implementation choices, not verbatim user requirements.
  This corrects A38's query/merging split. A40 implements the worker; A44 defines targeted metadata
  and A46 defines the current result shape.

- A40. **Ingestion worker (2026-10-20 design, implemented 2026-10-21).**
  One fava-events-owned worker processes handed-over records and due expirations. The producer only
  hands over its admitted record; cache work and observation delivery do not run on its call
  stack. Processing in one owner gives ordered decisions without a global mutation lock around
  ingestion. No wait-to-fill batch, fava forwarding worker, queue configuration, drain/flush
  receipt or new lifecycle API is selected. A private unbounded standard-library channel hands
  over arrivals and query-discovered expiry deadlines. Due expirations run between commands,
  with deadlines indexed by time. The worker sleeps on the channel until input or the next
  deadline and ends when producer handles disconnect after queued work. Query remains a direct
  synchronous read, independent of queued arrivals. This replaces A38's inline producer processing
  and A39's open mechanism; the user authorized implementation on 2026-10-21.
- A41. **Target cache boundary, agent design choice (2026-10-20), implemented by A44.** Remove
  `EventFacts` and its broad lookup/merge path from admission, cache writes and backfills. Submit
  additive events and event–relay associations without a pre-read. The cache owns idempotent
  same-ID storage merges; fava-events owns coordinate ranking, author-scoped deletion and expiry.
  Ask for compact coordinate ranks and only the target events/deletion metadata a decision needs.
  Use an exact ID-plus-author deletion index and coordinate cutoff metadata as the minimum
  proposed acceleration; adapter-local LRUs are allowed, not a second fava-events cache. Cold
  deletion verification may retract brief visibility. Optional Bloom/fingerprint experiments
  are not target requirements. Concrete method names, fields and encodings are not specified.

- A39. **Historical ingestion exploration (2026-10-19), target resolved by A40–A41.** The user challenges `EventFacts` and
  the broad per-event read path, proposes keeping producers running while fava-events interprets
  incoming records, and prioritizes low latency over occasionally showing a deleted record
  momentarily. fava-events retains interpretation; the cache receives events, event–relay associations
  and resolved changes without fava-events first reading history solely to merge those associations.
  fava-event-store-sqlite owns write batching; coalescing work for an observation belongs to
  fava-observations. Neither is a justification for fava-events batching. The cache's pending state is
  indexed by event ID and coordinate, as explicitly agreed by the user.
  The processing mechanism and targeted cache contract remain under discussion. A38 and Design
  below describe the current implementation, not approval of retaining its synchronous path or
  `EventFacts`; no queue, new LRU, shortened key or relay numbering is adopted here.

- A38. **Event-flow owner split (2026-10-17), input/merge mechanism replaced by A40–A41.** fava-events owns same-ID merging and
  replacement/deletion/expiry facts. Its earlier backfill-only/query split and stored-record premerge
  are corrected by A42: fava-events now returns coherent query results from neutral inputs and
  submits arrival contributions. It owns no observer registrations or membership. Input is synchronous
  through injected callbacks; fava has no forwarding queue. Named cache support is available
  when cold process-local state cannot decide an incoming event's relationship. Cache visibility
  is independent of disk flush. This replaces the direct-event backfill matcher, optional-cache,
  cache-bypass and observation mechanics in A28-A37.

- A37. **Runtime-source removal (2026-10-17).** fava-events receives ordinary full records through
  `update` and an optional `EventCache` at construction. There is no runtime source registration
  or standalone source contract. This replaces A28's read-only-source composition and A33's
  source-support admission. Direct support decides whether incoming records are useful; cache reads
  remain per query or observation and never occur in `update`. Candidate/support selection,
  cache-off behavior, relay admission, merging, expiry and persistence retain their current shape.

- A36. **Ordinary ephemeral records (2026-10-17, implemented 2026-10-19).** With today's
  requirements, fava-events has one admission, selection and snapshot path for every kind. No
  ephemeral record is ever sourced from the cache: `EventStore::write` excludes every ephemeral
  write before enqueueing. Notifications may coalesce; no arrival queue or occurrence handle
  remains. fava-events submits useful full records and all retirements to the cache. Reads and
  physical adapters are unchanged. This replaces A29/A34's
  occurrence-only behavior and A31's ephemeral exclusion at fava-events.

- A28. `begin` authorizes the first event-core implementation slice, not every sketch method or a
  cache integration. It replaces A1 and A4-A27, which describe the removed one-store `accept` and
  `Watch` design. A52 replaces A2 and A3: fava-events verifies relay-shown events, and A54 has a
  held signed copy of an id stand in for a relay's body when the signatures are equal. The current inputs are direct event records and the optional
  constructor cache (A37);
  they make one combined selection for `query` and `observe`.

- A29. **Current event-core correction (2026-10-13).** Direct retained records supply
  deletion and newest-coordinate support even when their events do not match the requested filters;
  a combined result applies each filter's limit after incoming and cached records are combined.
  An ordinary replaceable coordinate is `(kind, pubkey)` and ignores `d`; an
  addressable coordinate also includes `d`. fava-events schedules refresh at a
  retained record's expiry, so an open records view changes without later input. This replaces
  A8 and A11's old watch/store delivery mechanics and A23's claim that fava-events reads no clock.

- A30. **Expiry scheduling implementation decision (2026-10-13).** An fava-events owner has one expiry
  worker and one next deadline, calculated from the retained snapshots of its open observations.
  Repeated full
  record updates replace that deadline; they do not create another sleeping worker.

- A31. **Cache-runtime assembly decision (2026-10-14).** `FavaEvents::new(cache)` receives
  `Option<Arc<dyn EventCache>>`; the existing `fava_event_store::EventCache` is the only cache
  boundary. After fava-events merges an admitted record, it decides the full record and ids
  retired by its own deletion/replacement rules, queues them to that cache, and immediately refreshes
  observations. Cache IO cannot gate delivery or create a second semantic reducer. Writes receive no
  scope; `cache: false` remains a read choice. Repeated full records preserve actual events and
  relay observation values, including a later relay confirmation for an event fava-events already knows.
- A32. **Retained-cache-state implementation decision (2026-10-14).**
  `query(filters, cache)` and `observe(filters, cache)` accept the resolved cache-read choice.
  Opening or refiltering with it enabled backfills separate cache candidates and support facts; `false`
  excludes those facts, while direct input still uses the same selection. Refresh,
  ordinary input, replacement, deletion and expiry reduce this fava-events-held state and queue physical
  work without rereading or waiting for SQLite. A full input whose id was backfilled from cache merges
  its event and relay information; an input already replaced or deleted is not queued to the cache.
- A33. **Read snapshot and admission implementation decision (2026-10-14).** This replaces
  A32's shared retained cache candidates. A cache read produces one complete snapshot for the
  calling query or observation only; a failed read is that caller's empty snapshot and cannot reuse
  another reader's candidates or support. An observation reads its snapshot before taking fava-events'
  mutation gate, then registers and selects while that gate is held, so input between those stages
  remains in its first result. Routine input, replacement, deletion and expiry alter direct state
  and existing observation snapshots without cache reads or writer waits. Expiry removes events but
  retains deletion and newest-coordinate facts, so expiry cannot resurrect an obsolete record.
  `query`, `observe` and `refilter` take `cache` plus
  `Option<BTreeSet<RelayUrl>>` admission directly from the resolved `Scope`. `None` admits every
  combined record; `Some` admits it only when its merged relays intersect the set. An intended
  relay participates separately in the shared cache's current admission view (A59).
- A34. Replaced by A36. Same-id events and relay information now combine through ordinary record
  admission and selection (A51 removed intended destinations and relay observation times).
- A35. **Expired causal-input implementation decision (2026-10-14), replaced for expired arrivals
  by A51.** fava-events rejects an expired
  noncausal event. For an expired deletion or coordinate winner, it retains only the causal support,
  retires affected held events, refreshes observations, and queues the full record plus retired ids
  to the optional cache. This is the ordinary `update` path; it does not retain the expired event,
  reread SQLite, or wait for a cache write.

- A1. `FavaEvents::new(store)` takes exactly one `EventStore`; there is no fava-events without a store.
- A2. Replaced on 2026-10-26 (A52): fava-events checks the id and signature of events relays
  show; `fava-relay` does not. No admission type is added.
- A52. `FavaEvents::accept` calls the crate's private `verify_event(arrival, held)`, which calls
  `fava_primitives::Event::verify`. `verify_event` owns the policy of how to check; the policy
  grows there and `accept` does not change. Today's policy: an event shown by a relay (its
  `relays`) whose id has no signed copy held is checked once; one whose id has a signed copy
  held is replaced by that copy when its signature equals the held one and skipped otherwise
  (A54); an event with no relay source
  (the app's own, including unsigned pending ones) is not checked. An
  event that fails (`VerifyError::Id`, `Unsigned`, `Signature`) is dropped before anything is
  interned, written or emitted. `accept` queues and returns nothing, so the failure is not yet
  reported: the per-relay `invalid_events` total ([fava-relay](relays.md) A36) has no mechanism
  yet and is a pending decision. Quote, 2026-10-26: "fava-events checks signatures; let's make
  sure the validation is done in a very modular way as I will want to be able to make the 'how to
  check' algorithm more sophisticated. For now the algorithm is just 'check each unseen event
  once'. From the point of view of fava-events' accept() it should just call some internal module
  with verify_event(event, relay) or something like that, so > fava-events' accept() ->
  fava-events' verify_event(event, source) -> fava-primitives' Event::verify". This supersedes the
  2026-10-10 ruling's placement of checks at a relay-facing edge.
- A3. At the initial input edge, an external signed candidate may be recognized as a duplicate by
  consulting prior validation, even when its scope has `cache: false`. (Replaced by A52 and A54:
  fava-events does the Schnorr check and the signature comparison below, at `accept`.) That edge may compare the
  candidate's signature bytes with the actual held event instead of running Schnorr again: equal
  signatures establish that relay's good copy; different signatures mean skip that copy. It need
  not look an id up, and an id result alone neither establishes validity nor proves signatures equal. This narrow check is the input edge's decision; fava-events receives only the ordinary admitted
  event and neither repeats nor reports it.
- A4. For a held copy, `fava-events` delivers the held record with the batch's source added as an
  `Added` change to the watches whose filters match it, after the save; a watch already holding it
  gets the record replaced, not a second event. A copy whose source the held record already carries
  changes nothing: it is neither saved nor delivered. The `slow_observer` and `observer_latency`
  benchmarks caught the unchanged record being delivered again (1 to 4 times in 4.5 million
  deliveries).
- A5. A version of a replaceable or addressable event is newer when its `created_at` is later, or equal
  with the lower id. The best known version per coordinate is kept in memory for 4,096 coordinates;
  on a miss `fava-events` asks the store. An event that is not newer is ignored before storage.
- A6. When a newer version is saved, the removal of the version it replaces goes to every watch whose
  filters could match that old version by id, author, kind, `created_at` and `d` tag, even when the
  new version does not match that watch.
- A7. A deletion's targets are the stored events its author wrote that it names by id, and the stored
  versions of an address it names with `created_at` at or before its own, plus earlier events of the
  same batch that it deletes. They are found by store queries before the save. The deletion itself
  is delivered like any event; each target's removal goes to the watches whose filters match it.
- A8. An admitted ephemeral event is remembered among the last 4,096 ephemeral ids, delivered
  once as an `Added` change that never enters a watch's current records, and never saved.
- A9. `save` reports nothing per input; `fava-events` delivers what it decided at arrival, after the
  save. A failed save fails every saved event of the batch and delivers nothing. Two consequences the
  user accepted: a re-sent note whose deletion the store already holds can be delivered once, and an
  event that is already expired on arrival is delivered to the watches (fava-subscriptions drops an
  expired record at its own clock, [fava-subscriptions](subscriptions.md) A18).
- A10. No lock spans handling, saving and delivery. Two batches carrying competing versions of one
  coordinate at the same moment can reach a watch in either order; the store keeps the winner.
- A11. An event that expires while a watch holds it produces no removal; later openings do not see it
  because the store excludes it. An open watch is not told; fava-subscriptions removes an expired record
  from every open subscription at its expiration ([fava-subscriptions](subscriptions.md) A18), so a
  second expiry path in `fava-events` would repeat it (one door per thing). On 2026-09-14 14:05 an
  agent proposed an expiry timer in `fava-events`; the user did not choose it (14:07 entry).
- A12. A watch opens with `WatchOptions { include_history }`, the scope's cache flag.
  `include_history: false` skips the stored history at opening and at refiltering. A watch has no
  source restriction: the scope's
  exclusive relays restrict what an app observes one level up, once: `fava` passes the canonical
  `ResolvedScope`, whose optional exclusive set is the admission ([fava-scope](scope.md) A22), and
  fava-subscriptions applies it
  ([fava-subscriptions](subscriptions.md)). Deleted `WatchOptions.sources` by the user's 2026-09-15 07:36
  objection to source-restricted reads besides the scope and his 2026-09-11 rule that no API is
  kept because of a test. Folding `watch` and `watch_with_options` into one `watch(filters,
  include_history)` is still to do.
- A13. `FavaEvents` has no `query`: `new`, `accept`, `watch` and
  `watch_with_options` are its operations. A test that needs the current records opens a watch and reads its
  opening records. A `Watch` has no `current()` either: `drain().current` returns the same map.
- A14. A watch registers before it reads the store, so nothing accepted in between is lost, and its
  opening records are returned together with it.
- A15. Each watch keeps its filters, the records it currently holds and its undrained changes. The
  records share one `Arc` of each event, so two watches holding an event do not copy it. `drain`
  returns the net changes since the last drain (additions, then ephemeral events, then removals)
  with the current records they lead to. `live()` only wakes; it carries no events.
- A16. Watches with the same filter, ignoring `limit`, `since` and `until`, share one matcher entry.
  An entry is filed under its most selective values: ids; otherwise the smallest tag set of any
  letter; otherwise authors; otherwise kinds; otherwise it is checked for every event. Every tag
  value is keyed as text, whatever its letter, so `e` and `p` are not special (the user's question
  "why would e and p be special in any way?", 2026-09-15 09:10) and a filter value that is not hex
  still receives the events that carry it. The order (tags, then authors, then kinds) is an agent
  choice.
- A17. `fava-events` does not touch a filter's `search`; the one place that clears it is
  fava-subscriptions, through which every app read reaches `fava-events` ([fava-subscriptions](subscriptions.md)
  A19). The store's conformance suite and benchmark have no `search` case ([fava-event-store](event-store.md)
  A21).
- A18. The relay-facing receiver hands fava-events its admitted relay events in arrival order and ignores
  the results; the batch size and precise handoff are not settled by the input-edge ruling (see
  [fava-relay and fava-relay-pools](relays.md)).
- A19. The app's signed publication event is accepted through `FavaEvents::accept` with `Source::Local`.
  The Event a publication shows before it is signed never enters `fava-events`; the one event level in
  [fava-subscriptions](subscriptions.md) merges it. This differs from the user's 2026-09-15 words that
  fava-publications sends it to `fava-events` before its signature arrives and accepts it again once
  signed. Open: whether the unsigned Event goes through `fava-events`.
- A20. What a receiver does with an event it rejects, including whether a relay is recorded or
  flagged, belongs to that receiver. fava-events has no such behavior. The older relay-flagging idea is
  still open.
- A21. A local producer may pass its own constructed event into the normal event flow without a
  redundant check. The facade/handle placement of that producer call is an API choice, not a second
  admission path.
- A23. **Removed (2026-10-19).** `Clock`, `SystemClock` and `ManualClock` are deleted from
  `fava-event-model`; no store or `fava-events` component ever took one as a parameter. This
  entry's second half, "`fava-events` itself reads no clock", was already replaced (A29): its
  own expiry worker reads wall time directly via `Timestamp::now()`.
- A24. Stored events are handed to watches without any trust or validation judgment. A consumer may
  enforce the semantics it owns, but no downstream path repeats the check fava-events made at
  `accept` (A52).
- A25. `Watch::refilter(filters)` changes a watch's filters in place: records the new filters no
  longer match are removed, and the store is read only for what the new filters add (nothing when
  `include_history` is false). If that read fails, the watch keeps its old filters.
- A26. Cache-off changes only a watch's historical read. It makes no save decision. A successful
  relay publication saves its full event even when its scope has cache off; cache writes do not
  gate observation delivery.
- A27. **Proposed direction, not an approved API (Pad r33, reconsidered 2026-10-12).** fava-events may
  know about and coordinate with an optional cache, and may centrally decide whether an incoming
  event is useful (for example, not an older version of one already known). This keeps source
  handling implementation-neutral. It does not approve r33's two independent semantic reducers,
  a Feed framework, a delivery channel, or an API signature.
- A54. **A held signed event replaces a relay's body for its id (implemented).** For an arrival
  with a relay source, `accept` asks for the signed copy of that id already held: the interner
  first, else the cache's query by id (the one read `accept` already did; it now supplies the
  event). If one is held, `accept` continues with that event and the arrival's relays; the
  relay's body plays no part, so a relay that knows one cached id cannot send another body under
  it (for example a kind 5 with a victim's pubkey that deletes the victim's event). If nothing is
  held, or only an unsigned copy is, the arrival gets `Event::verify` as a new event does. An
  arrival with no relay source does no read. `verify_event(arrival, held)` in `verify.rs` owns
  this decision and returns the record `accept` continues with (A52).

  The held copy stands in only when the arrival's `sig` equals the held copy's. A different
  signature, or none, skips that copy: `accept` does nothing for it, so no relay is credited and
  nothing is delivered. The comparison is on the parsed signature, not raw JSON text, which is
  not kept and which relays may key-order differently. An author's re-signed copy of the same id
  therefore gets no relay credit. An equal signature on a fake body is harmless, because the
  held body is what is used. Quote, 2026-11-01: see Requested ("Signature comparison").
- A53. **Settled tasks (2026-10-30; implemented).** `FavaEvents::input()` returns an `EventInput`
  (`fava_event_model`): `record` is the event callback and `settled` runs a task on the worker, in
  order, after every arrival queued before it has been delivered through `on_change` or rejected,
  so both share one worker. Producers use it to order their own
  facts after the events they sent ([relays](relays.md) A43). A57 gives `record` a continuation.
- A57. **A continuation after handling (2026-11-02, the user's "if on_event_seen won't be called
  until fava-events has processed the event anyway (i.e. we've verified it) we can call the
  on_event_seen afterwards"; implemented).** `EventInput::record` is an `EventRecorder`:
  `Fn(EventWithRelays, Option<EventContinuation>)`. The worker calls the continuation after it
  handled the arrival, after `on_change`, with `Some(Arc<Event>)` when the event is valid and kept
  or already held (repeats get the held copy; superseded and ephemeral events included) and `None`
  when it was rejected, deleted or expired. `accept` returns that outcome from every path.
  `FavaEvents::accept` and `event_callback()` (an `EventCallback`, which `fava` hands to
  `FavaPublications::on_event`) pass no continuation. `fava-events` knows nothing about requests;
  [relays](relays.md) A50 is the user.
- A55. **`accept` stays one arrival at a time: no batching, no read-ahead of cache lookups
  (2026-11, agent decision answering the user's question in Requested, "Batching the worker's
  work").** Measured after the read-path change of
  [fava-event-store](event-store.md) A50 (commits `f39df20a`, `467da3bc`), per operation, this
  machine, before the change in parentheses:

  | operation | after | before |
  |---|---|---|
  | worker, new event | 37.5 µs | 466 µs |
  | cache lookup by id | 10.9 µs | 419 µs |
  | new-relay repeat, unheld | 27 µs | 224 µs |
  | repeat, held (equal signature) | 3.5 µs | 190 µs |
  | `latest` | 5.1 µs | 176 µs |

  The per-arrival cache cost fell by one to two orders of magnitude, so the cost that made the
  user call one-by-one reads "pretty crazy" (Requested, A50) is gone. Reading ahead to cover
  everything queued would add a second path beside the per-arrival lookup (one door per thing)
  for a saving of a few microseconds an arrival. The ruling that SQLite's preference cannot
  justify batching (Requested, 2026-10-19; checked unchanged in this file) is untouched: this
  decision rests on the measurements, not on any adapter. Limits: the burst harness did not
  saturate the writer (about 420 writes/s), so these figures say nothing about behaviour at
  saturation; delivery to observers is not in them; all numbers are from one machine.
  **Revisit** when a capture or harness drives arrivals faster than the worker drains them (the
  channel backlog grows without bound for the length of the burst) and profiling shows the
  per-arrival lookups, not the writer, as the cause. To re-measure, including delivery to
  observers and the saturated SQLite writer, use the
  [`fava-delivery-bench`](../../benchmarks/fava-delivery-bench/README.md) harness.
- A56. **No event LRU in front of the cache (2026-11, agent decision).** The hit rate of such
  an LRU was never measured. A hit could save at most about 24 µs of an unheld repeat (27 µs
  against the 3.5 µs held path of A55), and a repeat of an id the cache holds is already 3.5 µs.
  Two copies of event state (LRU and cache) would need their own invalidation against
  replacement, deletion and expiry. This closes the "not ruled out" in
  [fava-event-store](event-store.md) A50. **Revisit** when a real relay capture, replayed through
  `accept`, shows a repeated-id share high enough that the unheld-repeat path (27 µs) is the
  largest per-arrival cost in the worker profile.
- A28. **First-core implementation decision (2026-10-13), replaced by A37.** The former
  shared read-only source contract is removed. Shared event values remain in `fava-event-model`.

## Design

fava-events owns which version replaces which, what a deletion targets, when an event expires,
and coherent queries of the available event records. Input edges own admission checks.
Each `FavaEvents::new` creates an independent instance; clones share that instance's cache,
callback and expiration schedule.

### Implemented query and input boundary

`FavaEvents::query(filters, admitted_relays) -> Result<Vec<EventWithRelays>, CacheError>` is the
required cache's `query(filters, admitted_relays)` (A48, A61). The cache combines same-ID records
(signatures and relays merge), hard-deletes replaced and deleted rows, excludes expired events
before `limit`, sorts by descending creation time and ascending ID with each filter's limit
applied (`500` when omitted), and admits only the given relays
([fava-event-store](event-store.md) A49, A56). `fava-events` registers expiry deadlines for the
events it returns and propagates `Err(CacheError)` to callers (A61).

`FavaEvents::accept` and `event_callback()` always verify incoming events with
`VerifyTrust::Untrusted` (with signature comparison against an already-held signed copy, A54, A61);
`FavaEvents::accept_local` and `local_event_callback()` opt into `VerifyTrust::TrustedLocal` for
local/unsigned client drafts (A61). One worker evaluates Nostr rules through
`fava-event-model::rules` and `fava-event-store::resolve_deletions`, drops/aborts/skips cleanly on
`Err(CacheError)`, skips storing superseded arrivals, writes resolved `EventChange`s to the cache,
and invokes the `on_change` callback. The same worker processes due expirations between arrivals.
`stop_callback()` queues a publication stop on the same worker, restoring confirmed V1 from its
private in-memory `displaced` map when an unconfirmed replacement V2 is cancelled in the same
session (A61). Query remains synchronous and reflects currently readable state rather than waiting
for queued arrivals.

### Targeted ingestion and metadata

A40 implements the input worker; A44 implements A41's compact metadata and deletion indexes.

fava-relay and fava-publications hand over full records and continue. One fava-events-owned worker interprets
them and due expirations. fava-events neither waits for batches nor works in chunks to serve a
particular database or observation; fava-event-store-sqlite owns physical write grouping and fava-observations owns
coalescing work for its views.

The cache receives additive events and event–relay associations without an event-existence or
relay-history read first. It preserves signatures, accepts same-ID signing upgrades and merges
relay times monotonically. fava-events asks for a compact best-known coordinate rank only when the
incoming event has a coordinate, compares `created_at` and ID, and supplies the chosen winner.
Adapter-local acceleration and indexed pending visibility keep those checks local when possible.

Deletion checks use exact author-scoped target metadata and coordinate time cutoffs, not every
stored deletion event. fava-events retrieves only named deletion targets/affected coordinate versions,
checks authorship and time bounds, and sends explicit deleted IDs (A47). The interpreted target
markers go to the cache only. Retention of the bounded memory adapter remains
its own limit. No Bloom filter, shortened key or second unbounded cache is required.

Resolved cache changes become logically visible before a later decision consults them and before
fava-events reports them to fava-observations. Physical persistence follows independently. The change
carries only resolved IDs (A47); fava-observations applies them to its holders.
Only returned, unexpired records register query-derived expiry deadlines, so repeatedly
querying an expired unfinished publication does not re-enqueue its past deadline.

### Shared values and rules (`fava-event-model`)

- `Event`, `FilterSnapshot`, `FilterIndex`, and filter matching (`matches_filter`, `PreparedEvent`)
  are `fava-primitives`' ([fava-primitives](primitives.md)); `fava-event-model` builds on them.
- `fava-event-model::rules` owns the single authoritative Nostr lifecycle rules shared by
  `fava-events` and `fava-relay-server`: `VerifyTrust`, `AdmissionOutcome`, `verify_event`,
  `deletion_targets`, `supersedes`, and `check_lifecycle_gate` (A61).
- `EventWithRelays` is one event with the relays that accepted it (`OK` true) or showed it
  (returned it on a REQ). Intended relays are not in it (`fava-publications` keeps them), and no
  times are kept (A51). The shared cache's separate current-intention projection is A59.
  Relay updates use the full event and the relay. `merge` unions two copies' relays and keeps a
  signed copy.
- `EventRank` contains a winner ID and `created_at`; `CoordinateState` adds its deletion cutoff.
- `DeletionTarget` carries an interpreted author-qualified ID or coordinate cutoff.

The 2026-10-18 naming review describes the pre-redesign implementation; its broad fact-envelope
names are replaced by A41, rather than a compatibility surface to preserve.

### Observation boundary

fava-events emits timestamp-free event changes and resolved effects as IDs (A47), with the
cache's current intended relays supplied separately from confirmed provenance (A59).
fava-observations routes them by event ID and active filters, retains explicit IDs when
replaced, applies relay admission, and delivers individual added/updated events and removed IDs
([fava-observations](observations.md)). fava-subscriptions manages the
relay work those views request; neither owner repeats fava-events' replacement/deletion decisions.

fava-event-store-sqlite stores parsed event fields with separate event–relay associations
([fava-event-store](event-store.md) A43). Physical storage and observation matching remain
with their respective owners.
