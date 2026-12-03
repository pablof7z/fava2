# fava-subscriptions

How live event views request routing and relay work. Filtered records and one-shot reads belong to
[fava-observations](observations.md). Earlier Requested entries describe the combined event level that
combines accepted events and the app's own publications, what a subscription yields, what it
reports per relay, how live filter inputs change it, and when its relay work is released. Where
events enter and are delivered is in [fava-events](events.md); receiving inputs decide any checks; the store is
in [fava-event-store](event-store.md); how REQs are combined and shared on a relay is in
[fava-relay and fava-relay-pools](relays.md); which relays a request goes to is in [fava-routing](routing.md); the operation
context (account and relay choices) is in [fava-scope](scope.md); publications are in
[fava-publications](publications.md); `Live` is in [fava-live](live-values.md); protocol crates
built on subscriptions are in [Protocols](protocols.md).

## Requested
Messages marked *predecessor* were typed in sessions of the earlier repositories fava2 replaced
(NMP, Fava v1). They are quoted where they state a direction for reading events that still holds,
or that a later message changed.

> but event fetching would be just the normal NMP, right? … all we're doing is telling to NMP "I need to retrieve whatever is nevent1... or naddr1..., npub1, nprofile1... and let NMP deal with relay hints in the bech32, outbox, cache, replaceable versions coming out of order, deleted events, etc -- we'd just render whatever is right but not encoding anything determining what is right in all this, right? I mean, these all things that NMP already has to do, like if it serves as the naddr1 something it has on the cache but then it sees there's something newer coming on the wire it'd would just replace in the reactive livequery the new version -- correct? …

2026-07-12 18:06, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`. *Predecessor.* The app asks
for events; the library owns relay hints, cache, replacement and deletion, and a newer version
replaces the old one in the live result.

> … incidentally, is there a way from NMP to delete those events? or to query those events? like I imagine it would be useful to be able to check which events are in the outbox? something like a livequery with {} filter (empty filter) and some way of saying "only match the outbox" …

2026-07-26 23:12, Claude Code session `d736eb69-e133-4baa-a046-666d7e0bb2ec`. *Predecessor.* Idea
of a separate way to read queued publications; changed by the next entry.

> the reason why I think reading from the outbox via a separate thing creates a second path of what should already be being served through one path; livequery must already serve stuff from the pending items, otherwise if I publish something we need to fake the optimistic publishing synthethically, but if the "pending publications" behaves exactly like a relay it's just another entity (like a relay) that sends us an event.
>
> I might be persuaded that my thinking here is not correct, so feel free to push back, it's more of an instinct that I have

2026-07-26 23:35, Claude Code session `d736eb69-e133-4baa-a046-666d7e0bb2ec`. *Predecessor.* This
changes the previous entry: queued publications reach readers through the ordinary read, not a
second path. First statement of what fava2 calls one event level (confirmed for fava2 on
2026-09-15 and 2026-09-19, below).

> … Yes, of course I didn't mean that nip17 should introduce a separate querying approach, parallel to the existing querying system! I meant that any routing crate should use the querying system to retrieve the data they need! …

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*
*Adjacent* (routing, protocols): routers and protocol crates read through the same subscriptions
an app uses.

> … 4. "aren't deleted yet" --- if you understood the allergy, how my skin crawls, when I see you defaulting to NOT removing DIRTY code for STUPID backwards compabibility reasons to maintain backwards compatibility with something that literally has no external users.... it just enrages me so much.... …

2026-07-28 21:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*
*Adjacent* (product): no compatibility code for consumers that do not exist (A7).

> … 2. ideally the app is able to peek into what events came from what relays, again, just as something that engine.observe or livequery or whatever, already provides apps (again, this is also required regardless of nip29; any REQ needs to be able to explain from which relays we receie different things). nip29 has special mechanics here though because the 39000 metadata event, for example, is "replaceable" but would be signed by different pubkeys, so the app would receive both; I think we can just let it up to apps to navigate divergences here on this stuff; we just surface the different versions each relay provides and let the app navigate it.

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor*,
answering an agent's list of implications of multi-relay groups. A result says which relays it
came from.

> can't the crate provide like a demand filter or something like: engine.observe(nip29::discover(... some conditions ...)
>
> the reason I ask this is that we made composable queries very much for this kind of case, for example a normal approach would be "give me all nip29 groups where I'm a member of" which translates to kinds:[39000,39001,39002], "#d": [ < { kinds:[39001], "#p": [$currentPubkey] } > ] or "give me all nip29 groups where a user I follow is an admin:
>
> kinds:[39000,39001,39002], "#d": [ < { kinds:[39001], "#p": [ < { kinds:[3], authors: [$currentPubkey] } > ] } > ]

2026-07-29 11:48, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* The
result of one query feeds a field of another, and a protocol crate builds such queries rather
than its own read path.

> couldn't we do like group_query = nip29::query([ relay1, relay2 ]) and then use the LiveQuery(group_query.groups_where(nip29::member_is($currentPubkey))  etc etc?

2026-07-29 11:54, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* An
idea for the shape, not settled.

> kill group_discovery_demand obviously

2026-07-29 11:55, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*

> … this is incorrect; we already put sig: "0000000..." while the remote signer responds; I'm very confident this is something you told me you had already done somewhere else (although I wish the sig wasn't a bunhc of 0000 but rather either null or "" or something like that or even explicitly "signature-pending")

2026-08-12 10:17, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. *Predecessor*, answering an
agent's claim that an unsigned event cannot enter an ordinary live query. An event waiting for
its signer is readable; the user would prefer a marker other than all zeros (see A17).

> … 11. … if I say "hello" in a chat, while offline, it should show up on anything that has an nmp.observe() that matches it. But, obviously, it must carry the right pubkey, even though I don't have a signature yet. …

2026-08-12 11:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Predecessor.*

> … 8. I think we are still not aligned here; the groups.observeAll() should just be, mostly, a wrapper around nmp.observe(), using the LiveQuery stuff.
> …
> the groups.observe(groups: groupsOFPeopleIFollow, records: [.metadata, .members, admin]) is just a wrapper that gives a more idiomatic wrapper (instead of just the raw event), but it should essentially be equivalent to a LiveQuery of REQ kinds:[39000,39001,39002], "#d": [< REQ kinds:[39002], "#p": [ < REQ kinds: [3], authors: [$currentPubkey] ] >] …

2026-08-12 15:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Predecessor.* *Adjacent*
(protocols): a protocol crate's observation is the ordinary one with typed values on top.

> yeah, I think the output of a live query that gets fed into another reactive query needs more richness than just "extra tag x" -- more like a map/reduce style? for example kinds:[3], authors:[$currentPubkey] might come (and does come) with broken pubkeys like [ "p", "_@f7z.io" ] from broken clients

2026-08-12 15:52, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Predecessor.* Mapping each
result event to values before feeding another query.

> I remember that at one point during design of livequery an agent had asked me if we could use just a non-closure way for reducing the output of a query, which I guess we are kind of revisiting now; and the reason it gave me was that a closure (if that's what we're doing now) had very terrible implications in terms of performance, and in terms of crossing the ffi thing I guess -- I don't know -- is that the case?

2026-08-12 16:18, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Predecessor.* The agent
answered that the earlier non-closure decision still held and the new work extended that
non-closure model (typed per-tag decoding, structured relation keys, contributor counting); the
user answered "perfect 👍" (16:21, same session). That concerned NMP, which crossed an FFI;
fava2 maps with a closure (A16).

> yes, the only point I would raise is about ensuring we are not duplicating code for the "scoped REQ" and that we are reusing the same semantics that already exist in the codebase for subscriptions/one-offs. There's even very good reason for this: if r2 was already connected, we already have a subscription that matches the existing event coordinate, we already know we have the latest version of that event, so, per the existing REQing code, that subscription would NOT execute in the r2 relay, again, because we alerady have the latest data. …

2026-08-15 09:27, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`. *Predecessor*, agreeing to an
agent's design in which a publisher checks a relay for a newer event version before sending. The
check is an ordinary read, not a separate query path. The same message was sent again at 09:29.

> no, I'm not saying invent a special publisher one-off; I'm saying the ONLY one-off path that should exist should behave in this way. Am I right?

2026-08-15 10:11, Pi session `01a004d2-23ed-71c4-899e-fe38cde3653f`. *Predecessor.* One one-off read
path for every caller. *Adjacent* (relays): which open REQ already covers a narrower question is
relay work.

> what kind of diagnostics are available for an app wrt to a live subscription? i.e. what can an app possibly show about a LiveQuery it sent?
>
> i.e. on what relays its executing? what's the actual filter that each relay received? events that came back from the relay? relays where it wants to execute but hasn't yet? what else? bad signatures a relay sent us? …

2026-08-15 10:52, Pi session `01a0050b-d2b4-7db4-95ce-5b1b27e5a313`. *Predecessor.* A question; it
lists what the user expects a subscription to be able to show.

> … I will use REQ to mean livequery or one-off; they should behave in the same way.
>
> REQ ids:[1], if we have it already -> no REQ
> …
> and related, livequeries for REQs that cannot possibly ever match something else should be autoclosed; i.e. a livequery for ids:[1] should behave exactly like a oneoff *once* we have served the full query. -- this is far less important and if it's complex in any way to do we shouldn't do it.
> …
> This whole ids query thing I'm exploring here is BRUTALLY less important than the previous thing we were talking about btw and if it doesnt line up it's probably not worth changing it (yet, if ever) -- I'm mostly just curious

2026-08-15 11:45, Pi session `01a004d2-23ed-71c4-899e-fe38cde3653f`. *Predecessor.* A live read and a
one-off read behave the same. Closing an ids-only live read once every id is held is an idea,
not settled; the user later asked for it only as a "very unimportant" issue (11:56).

> " do apps see raw NIP-01 wire filter JSON on an observation frame, or is that diagnostics-only"
>
> I'm fine with either; that said, I would slightly prefer its diagnostics-only, but I don't care that much -- what'ever it's cleanest

2026-08-17 17:05, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. *Predecessor*,
answering an agent's question. Changed by the fava2 statements of 2026-09-07 08:34 and 2026-09-14
19:09 (below), which put the filter each relay received on the subscription.

> why not just have Demand( \<filter here>, relays: [ relay1, relay2 ]) and that's it? if there's no `relay` attribute then it's Auto... isn't that a lot simpler?

2026-08-17 20:13, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. *Predecessor.* Explicit
relays, otherwise routed; today that choice is in the [fava-scope](scope.md), not the request.

- Combining REQs, 2026-08-17 and 2026-09-09 (the first *predecessor*): requests are combined at the relay level, a subscription places demand per relay as routes arrive, and the relay level refcounts an open REQ that covers it. Quoted in [fava-relay and fava-relay-pools](relays.md).

> … yes, good! they should! they seem very stupid

2026-08-17 21:06, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.* An agent
said that if "empty means route it" works, separate read-routing and write-routing types and half
of the request type go away; the user agreed.

> delete a post => delete from the feed instantly.
>
> and no, it doesn't cost a bunch of fucking checks -- you mark it as deleted in the events database right away, you find active live queries that would match the deleted event and tell them to remove that event from their live query.

2026-08-18 21:06, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.* A
deletion reaches every open read that holds the event as a removal.

> … REQ-HIST-001: not important; we don't need to concern ourselves with any guarantee -- if the app wants more backfill they can send queries themselves
>
> REQ-HIST-002: let's not do any automatic negentropy, at least not for now; apps that know they need to do a lot of syncing can explicitly demand negentropy syncing. …

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor*, ruling on
candidate requirements an agent listed. No automatic history backfill or sync behind a read.

> parity = the lazy version is wrong

2026-08-19 20:11, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor*, answering an
agent's question whether `observe()` should hold its subscription as soon as it is called (as the
Swift SDK did) or only once the app starts collecting (as the Kotlin SDK did); the agent recorded
the eager form as canonical. A read starts its work when it is opened (A20).

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, but primitives should be carefully designed instead of, for example, having many different ways of construting an event. …

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor.* One way of
querying (see [Product](product.md)).

> RouterQueries, RouterObservation => no, why does this need a special vocabulary? why can't it just be the existing types for that? I don't like these "Router*" things, sounds like a hack

2026-08-23 19:07, Codex session `01a02ff6-64ec-7b92-9e1d-d6188d6b440f`. *Predecessor*, rejecting
router-specific query types. *Adjacent* (routing).

- Reusing recent relay checks, 2026-08-23 to 2026-09-10 (the first three *predecessor*): the user floated letting a read accept results checked within a given time, and reuse by containment rather than exact equality (2026-08-24); decided on 2026-09-12 09:19 (below). Quoted in [fava-routing](routing.md) (2026-08-23, 2026-08-24) and [fava-scope](scope.md) (2026-09-03, 2026-09-10).

> ah what we can do is aggregate two queries into a single feed I guess?
>
> feed = [ Query....from_relays([relay1]), Query.....from_relays([relay2])]

2026-08-24 14:43, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. *Predecessor.* An agent had
said one query cannot pair different groups with different relays. Idea, not settled.

> what's the .await? at the end of the observe? the idea is that the observe is reactive, right?
>
> use examples that illustrate the reactive nature, for example let's make a feed of "all chat messages of all groups the people I follow have in their 1009" -- put that as the first example

2026-08-24 14:48, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. *Predecessor.*

> use a reactive $current pubkey in your example

2026-08-24 14:54, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. *Predecessor.*

> and remove all these fucking .limit() bullshit

2026-08-24 14:55, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. *Predecessor.*

> huh?! requires a limit?! why?!

2026-08-26 12:04, Codex session `01a03dec-d687-7db3-a93b-0530618ea07d`. *Predecessor*, after an agent
said content queries require an explicit bounded limit. Followed in the same minute:

> no, no hash out -- this is outright WRONG -- remove it

2026-08-26 12:04, Codex session `01a03dec-d687-7db3-a93b-0530618ea07d`. *Predecessor.* A read never
requires a limit.

> … It should just be account and stuff immediately related to it like publishing publishes with the right account, queries get automatically recompiled when the account switches if it’s using a $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. *Predecessor*, scoping an
e2e app. A filter that follows the current account changes with it.

- Authentication, 2026-08-30 to 2026-09-01 (*predecessor*, four messages): a read was to run as the current account unless the operation named another (2026-08-30, later changed: the app's policy decides, 2026-09-01 15:39, and receives the scope's account, 2026-09-11 18:11; see [Authentication](authentication.md) A11), with no per-query relay access or AUTH policy, and observe knows nothing about authentication beyond seeing that it was stopped by it. Quoted in [Authentication](authentication.md); the one message behind A29 stays below.

> yes, and also if an observe() starts, relay sends "you need to auth", the app chooses to auth, the data should start flowing in without the app having to do anything.
> …
> 3. observe/publish CAN see auth-required as a status, but this is completely independent from the functionality that causes #4
> …
> this is DIRECTIONALLY what I have in mind, not that it must be taken literally

2026-08-31 12:36, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor*.
The "yes" answers an agent's eleven-point restatement of what the user wanted from
authentication, including that a query stopped by authentication resumes and delivers after
approval, and that the app can see which relays are asking; two of those points were changed later
(2026-09-01 14:39, 2026-09-03 10:08). The points are listed in [Authentication](authentication.md).
*Adjacent* (authentication).

> 1. there should (almost) never be two ways of doing the same thing -- for example in fava we had routing engines having a different way of querying relays that was different to how apps queried relays. That's an immediate tell of a bad design. …

2026-09-03 08:06, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor.*

> … * this is completly missing the reactive queries stuff, which is super complex and long

2026-09-03 08:50, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor*,
reviewing the first fava2 specification draft.

> does it capture the requirement of pagination of a feed?

2026-09-03 11:06, Pi session `01a066f1-a7cd-7654-8cc3-235978de5fae`. The agent answered that only a
query `limit` was captured, not pagination. Changed on 2026-09-07 10:12 (below).

> … routing is always skipped if the read/write is done with an explicit list of relays

2026-09-03 20:47, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (routing, scope).
Later made a choice in the scope: explicit relays default routing off, and routing can be added
(2026-09-17 10:09, quoted in [fava-scope](scope.md)).

> … it should be perfectly possible to be offline, publish a kind:1 p-tagging someone's pubkey
>
> the event becomes immediately visible (as unsigned if the signer is not yet available because we're offline) in observers that have filters matching the new event. …

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (publications).

> … * how do we efficiently multiplex such that a subscription that executed in relay1.com for a certain filter ends up being matched if another subscription retrieves events that match from another relay (assuming the first subscription didn't say *exclusively* from relay1.com) …

2026-09-03 21:22, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. An event matches every open read
whose filter it fits, whichever relay or request brought it, unless the read admits only certain
relays.

> … The MVP should be able to satisfy the requirements of ~/Work/mosaico project
> …
> * reactive queries …

2026-09-03 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Sent again at 2026-09-04 07:07.

> I also wonder where do we put a reconcilier to efficiently multiplex events.
>
> for example
>
> an observation starts for kinds:[1111] in one part of the app, stuff is read from the event cache and handed over to that observation, another observation starts asking for kinds:[1111], authors:[1] which causes fava to connect to 1's outbox relay r1.com, we find some new kind:1111s from author 1. Data comes in from the relay into fava, the first observation's filter matches the incoming event so it receives it. …

2026-09-03 21:59, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (events).

> the design should allow for crates like fava-simple-groups to provide DSL that turn into Query, for example simple_groups::bookmarked_groups_by(fava_follows::followed_by(fava.current_pubkey())) subscription that says "give me metadata, admin list and members list for those groups"
>
> and simple groups would be able to provide some form of wrapper so that the events can be mapped like I think fava v1 had some way of mapping a kind 39000 (nip29 metadata event) so that the app can do on the resulting metadata stuff like print(metadata.name) …

2026-09-03 22:04, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (protocols).

> … I think this is wrong and I actually think giving some special thing to routers is strictly worse -- Subscription will be a public interface so if it changes applications will also need to change, so if we break it for external consumers we can also break it for Router.
>
> the one thing I didn't see spelled out is that any subscribers, and routers benefit from it, need to know when a relay sent EOSE so can know "there's no 10002 for pubkey 1"
> …
> To be clear, a NIP-46 signer should EXCLUSIVELY use exactly the same public consumers to say "I need to subscribe on relay x to filter y" and shit like that; it shouldn't be some constumized thing; just use exactly the same shit all external apps would use.
> …
> this sounds like it's coupling a specific reactive value (account) inside a subscription -- how is that not just another reactive value like the result of a subscription? i.e. how is current_account() being reactive not exactly the same "I can change" value as \<kinds:[3], authors:[1]> --> both can change, both need its consumer to be able to react to it? …

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`, answering an architecture
review. Routers and signers subscribe through the public subscription; a subscriber can tell when
a relay sent EOSE; the current account is one more live input.

> let's focus on on queries, routing, subscriptions and relays and their integration, no backwards compat.

2026-09-06 20:25, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, choosing the scope of a change
an agent proposed for queries, routing, subscriptions and relays (A7).

> that surface DX is too verbose, leaks too many details to app-level
>
> "EventSlectionTemplate"? "EventSelection"?
>
> I want the minimal boilerplate possible for an app to be able to do stuff like the following (pseudocode!)
>
> fava.subscribe(Query({ kinds:[9999], authors:[ fava_nip02::followed_by([ fava.session.current_account() ])])
> …
> * shouldn't all queries are reactive queries, shouldn't they be?
> * "tag_scalar"? what the hell is that? that's a very obscure name
> * "EventSelection*", "ValueField", "scalar", "ValueSet".... what are all these weird names?
> * routing is always automatic *unless* the app specifies relays explicitly: fava.publish(builder.with_relays([relay1, relay2])) or fava.subscribe(Query(\<filter>....).with_relays([relay1, relay2]))
> * separating "ReadRelay" and "WriteRelay" as a type is kinda strange; doesn't the context tell us if we're reading or writing already? why separate it? …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The request shape is pseudocode;
relays passed with the request were later moved to the scope (2026-09-17, [fava-scope](scope.md)).

> ok, I guess that's good -- so.... now what?

2026-09-06 21:24, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent proposed that a feed's
authors come from the follows of `fava.accounts().current().live()`, and that no selected account
means no matching authors, never an unrestricted query; the user accepted.

- An agent said the next piece to design was what a subscription's current value returns:
  results easy to use without making the app follow every discovery step, where empty results
  must not hide loading or failure; the user answered "ok" (2026-09-06 21:25, Pi session
  `01a07702-4d7e-749b-8a2d-d4933d976e56`). The answer accepts that as the next topic to design and
  states no rule of its own.

> … # Creating a feed
> The TUI app can allow the user to choose the kind numbers to include in the feed, when the input changes, the feed automatically changes just like the current account changing also changes the resulting feed, or just how following someone changes the feed automaticaly, etc.

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, from the outline of an API
exploration document the user asked for. Any filter input can change a live feed.

> … 7. I really dislike the Loading/Ready/Incomplete states; we should just report outcomes, not interpret them / label them. I.e. say for example "this query maps out to these relays and this is a stream of their current results like "{ relays: { 'relay1': { eosed: true, events: { new: 5, known: 7, [replaced]: 9 (i.e. perhaps we know relay1 has an older version of replaceable event with coordinate x so maybe we can show that, but this is extremely non-important if it's hard to get or computationally expensive, etc) } }, none of this level of details is anywhere remotely necessary to be decomposed in this way for 99% of cases, most of the time just saying "this query resulted has EOSEd in these relays, and we're still trying to connect to relay x, y and z and relay a, b and c rejected the REQ with ...." is more than enough.
>
> 8. Are settings/reports of queries provided at the fava.subscribe() level or at the Query() level?
>
> I.e. if I have fava.subscribe(Query::new().kinds([9999]).authors([Query::new().kinds([3])])), can I specify that the inner Query (the one with kinds:3) uses the cache exclusively and query 2 (the one with kinds 9999) uses exclusively relay a, b and c? …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Per-relay outcomes, not
aggregate interpreted states. The nested-scope question continues below and in
[fava-scope](scope.md).

> … 8. that's why I was pointing towards something more explicit or fined-grained like .scope like `fava.scoped({ .... }).query(....)` because all combinations are valid, for eexample I might say "only from relays 1 and 2 but only load from cache, don't actually ask the relays, unless the last time we asked one of the relays was 1 day ago" …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (scope). The
"unless the last time we asked" part is the recent-check idea decided on 2026-09-12 (below) and
taken up again on 2026-10-28 ([Reusing recent relay checks](#reusing-recent-relay-checks)).

> … * publish queue's store adapter should also serve as a cache, i.e. if I publish a kind:1 while offline and I have an active subscription, my unpublish kind:1 shouldn't be in the event cache because it might not even be signed yet (remote signer for example), but it should be in the unpublished store so that the store can also provide matching events for a subscription

2026-09-07 09:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (publications).

> is there a reason not to use fava.scoped().query() like I'm using in the examples instead of this fava.subscribe(Query::new()...)? I keep using `fava.subscribe(fava.query()) but I get the feeling you don't agree with it? is it a bad idea?
>
> maybe it is, I don't know. …

2026-09-07 09:41, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Idea, not settled.

> and this DSL still allows for the reactive queries pattern, right?
>
> let sub = fava.subscribe(fava.query().kinds([1], authors: [ nip02::follows_of(fava.currentPubkey()), nip02::follows_of('someotherpubkey') ])

2026-09-07 09:48, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> ok, so we've converged on that -- update the file -- what else should we tackle before we make this an explicit agreed-on API contract?

2026-09-07 09:53, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent said the combined
authors form a deduplicated union, that the subscription updates when the selected session or
either follow list changes, and that `fava.scoped(...)` settings apply to the outer query while
the nested follow queries keep their own scopes; the user agreed. The nested-scope part is
changed on 2026-09-10 08:57 (below).

> … 3. "check reuse" simply means "don't create a subscription for this item if check reuse is satisfied", but it doesn't mean that *another* part of the app can't have a live query that is retrieving data -- the "check reuse" query MUST receive whatever is coming in from the matching subscription. I.e. it should be possible to show a query that never initiates any subscription on a relay but that shows stuff coming in live from other subscriptions
>
> 4. we don't need to overengineer this, but, if it's easy to implement, we could say that if an event will be published to relay 1 and the query could include results from that relay, the unpublished/unsigned event should be shown (i.e. publish to r1, query is NOT explicitly events form r2). If the query is no cached items then the event doesn't match (i.e. the publish queue store is a store after all) -- perhaps the name shouldn't be scoped({ use_cache: bool }), maybe it should be `from_stores: bool` …

2026-09-07 10:09, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. A read that asks no relay still
receives what other reads bring in. Item 4 is an "if it's easy" idea (see [fava-scope](scope.md) A8).

> 1. lossless list-edit conflicts => out of scope
> 2. group timeline refs => tell me more, what do you mean?
> 3. pagination => out of scope

2026-09-07 10:12, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, ruling on items an agent
said needed their own agreed contracts or explicit exclusion from the first API contract. This
changes the 2026-09-03 11:06 question: pagination is out of scope.

> I want to introduce a fava-feed that is a wrapper to consult a feed of events; what I would imagine is that it handles stuff like pagination, sorting algorithms and stuff like that, but I'm not sure how to design it, like say if I have an app that shows a list of events given a bunch of different subscriptions

2026-10-29, Claude Code session `89a853ce-9fc3-4a75-987e-b08ed884e637`; exact UTC time
unavailable. This changes the 2026-09-07 10:12 ruling that pagination is out of scope, and takes
up the 2026-08-24 14:43 idea of aggregating queries into one feed. Both are specified in
[fava-feed](feed.md), which holds the later requests of this thread.

> read … -- this is how things should work

2026-09-09 13:48, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, endorsing an agent-written
architecture document on demand for relays and REQs, which these specifications replace.

> … routes are streamed in.
>
> we might start with 0 routes for alice and bob, when a hit comes in for a pubkey, we consider that result in the query.
> …
> if theres a kinds:[0],authors:[alice,carol] on relay1 already executing and we receive a new kinds:[0],authors:[alice] on relay1 then, the second query would not execute at all, it would just increase the "refcount" (or whatever mechanism we use) of the running query; the current state of alice's kind:0 would come from the cache, of which we know for sure that we have the latest information relay1 would have served anyway. …

2026-09-09 19:37, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`, answering an agent's
questions on partial routing and joining an already-running REQ.

> … also, if a fallback relay is used because the outbox router replies with EOSE and we dont have a 10002 for an author, and we REQ from the fallback, and later on the author DOES publish a 10002 and we receive it because the outbox's router 10002 was still subscribed, we DO NOT need to close the fallback relay's REQ, we just open a new REQ for the relay we want, but no need to remove the one from the fallback relay; once the observed query is no longer needed it just gets cleaned as normal.

2026-09-09 20:00, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. While a request is unchanged
its relays only grow. *Adjacent* (routing).

> … to be very clear of the very high level picture I have in mind.
>
> * the app expresses a query for kinds:[0],authors:[alice,bob]
> * routers might say use r1,r2,r3 for alice, use r3,r4 for bob -- the resolution of the routers might be separated by different times, might be 1ms, might be many seconds
> * whatever routing is expressed, can cause the establishing of a connection to some relays
> * caches backfills of data are irrespective of the routing and ocurrs independently of routing, i.e. if we had some kind 0 of alice the app gets it.
> * if there was a query for alice,carol's kind 0 on r1 we can increase the recount of that query; it doesn't execute the same REQ again
> * we don't "recompute" queries that have already exeuted, if there was a kind 0 req for carol on r1 we don't "recompute" to close carol's kind 0 req to ask for carol,alice's kind …

2026-09-09 20:33, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Cached matches reach the app
independently of routing; the message goes on about combining REQs on a relay (quoted in
[fava-relay and fava-relay-pools](relays.md)). *Adjacent* (routing).

> … fava.scoped({ with_account: bob, use_cache: true, use_relays: true, relays: [relay1, relay2] }).subscribe(fava.query({ kinds:[0], authors: [fava_nip02::follows_for(bob)] }) (this scope applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and fava_nip02::follows_for. …

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`, from a request to capture the
scoped design. This changes the 2026-09-07 09:53 agreement that nested follow queries keep their
own scopes: one scope applies to both. Met for a query held in a filter field: `LiveQuery`
([fava](fava.md) A31, A38).

> when you say "query running code" what do you mean? shouldn't that code, what actually executes a REQ in a query, live in fava-relays?

2026-09-10 09:13, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (relays).

> … * ideally we would be able to have a very /simplify way of building in a way that allows us to see "this query had this part of its filter executed in this relay because router X said the following", or "we published this event because router X said that ....." -- no need to persist that information beyond runtime. ------ this stuff is very cherry-on-top and shouldn't add much complexity or code at all …

2026-09-10 10:31, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`. *Adjacent* (routing).
A wish, marked "cherry-on-top"; not built (A28).

> … outbox could keep a use_cache true, use_relay false for kinds:[10002] -> that way any new 10002 that comes in for whatever reason matches it and it updates its LRU

2026-09-10 11:26, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. A router reads with an
ordinary subscription that asks no relay.

> … I want to understand the first cost more, because I absolutely dont want that bullshit lookup thing. but why is it needed? I still dont understand, why can't any router just do fava.subscribe() or call whatever fucking bullshit it wants

2026-09-10 11:57, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`, rejecting a router-only lookup
trait. *Adjacent* (routing).

> "Cost of the watch. When a new relay list arrives, Outbox re-parses only lists newer than the entry it holds. No extra indexing; revisit only if profiling says so."
>
> this should be a VERY normal process for ANY subscription; if there's any boilerplate bullshit or any work outbox router has to do just to say "this new event came in on this observation", then we need to fix that on the subscription side, not add fucking bullshit boilerplate in outbox and in ANY OTHER FUCKING THING THAT CONSUMES FUCKIGN EVENTS! …

2026-09-10 11:59, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Learning what a
subscription just received needs no consumer-side bookkeeping.

> remove "changes_since" thats absolutely insanely hrorible! how is that not just a fucking feed that gets drained whenever a subscription emits some fucking signal???

2026-09-10 12:07, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> ok, whatever, we'll revisit this shit somewhere else; just keep this out of the pad and have the stupid outbox router do the stupid recomputation internally; I will take how subscriptions actually work somewhere else in a different session

2026-09-10 12:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, when an agent offered a
channel-based feed. Taken up again at 20:21 (below).

> … the relay is either connected or not, if it's not connected then any req that lands there is on pending, and when the relay connects it's sent to the relay, there is no "connecting" state for REQ, there is no "writing" state for REQ, we either called relay.req() or we fucking didnt! if we did, that's it! that's fucking enough. it can go into maybe some "limited" or "restricted", whatever the fuck nip-01 says about relays closing a REQ.  "Ended(why)", fucking retarded, is it active (as in, we sent the REQ), we do want to know "did it send EOSE?" but that's not a state, that's a flag on the query. …

2026-09-10 18:52, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, rejecting an agent's
REQ phases. *Adjacent* (relays). On 2026-09-14 15:23 (below) the user described a subscription's
per-relay status as "in EOSE" or "waiting for the relay to come online".

> … so these relay.req() will... wait? wait for what? this shit doesn't need to wait for fucking anything, it just needs to stream whatever fucking thing the relay sends back, like the fucking events, or signal when the fucking thing eoses or whatever
>
> I guess this is a good moment to attack how subscriptions should actually work since this is obviously completly intertwined

2026-09-10 20:21, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> unsigned publications need to be included (i.e. I should be able to publish something while offline and see it as an unsigned event because my signer is not available right now) …

2026-09-10 20:28, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
question whether subscriptions include unsigned publications.

> with your proposal, we still keep the "reactive queries" feature, though, right?

2026-09-10 20:38, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent had
proposed that subscriptions return events plus unsigned publications, that protocol crates map
events in their own code, and that request fields accept live sets.

> … does that mean that in something like
>
> let follows = fava_follows::follows(&fava, me);             // Live\<BTreeSet\<PublicKey>>
> let reactions = fava.subscribe(Filter::new().kind(Kind::Reaction)).authors(follows);
>
>
> if I follow someone new the subscription for reactions does not get resubscribed automatically?

2026-09-10 21:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> that sounds good, /opsx:propose

2026-09-10 21:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent asked to
confirm three points: a signal only says "changed" and values are read fresh; a changed request
gets a fresh route and REQs it no longer needs are closed; publishing fixes `created_at` so an
unsigned event keeps its id. The user agreed.

> … The rebuild the whole db per accepted event is obviously completely unacceptable and must be properly designed.
>
> An algorithm to match incoming events with watchers obviously needs a properly optimized algorithm that’s stress tested and with its performance measured. …

2026-09-11 12:06, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (events).

> … Events come from relays, they are sent to fava-event which multiplexes the event to interested observers, and sends it to the event cache.

2026-09-11 13:38, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (events);
the order was later changed to save before delivery ([fava-events](events.md)).

> Request::from shouldn’t be kept because of a fucking test! /cohesive ! /simplify
>
> No req_as. The use of the account is just in case a relay demands auth so we may auth with that account
> …
> 10 no. Also, ephemeral events should never be written to the cache. One ray REQ serves several subscriptions but it’s not the event cache the one that multiplexes to active observers like I said a million times! It’s fava-events the one that matches and delivers to active subscribers. Event cache is completely separate responsibility!!!

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. A request names no
relay source of its own; the account in a read's scope is only for answering AUTH.

> … 2 yes, if a relay issues some authentication requirement because of a req the auth policy is enacted (with the account on the scope as the one the auth policy receives)
> …
> 8 caches that can support it should allow starting the subscription with results sync; up to the cache (send a sonnet subagent to see how ndk’s NDK.subscribe() supports bringing in results synchronously as well as emitting them async afterwards depending on cache adapter)

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
numbered questions (A20).

> … Reusing recent relay checks:
>
> KISS. No support for it at the primitive level. Only outbox router locally supports this in some in-memory state it tracks so it’s not constantly asking for 10002 of people. KISS. We might revisit this decision later but for now just build it in the outbox router. …

2026-09-12 09:19, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. This settles the
recent-check idea of 2026-08-23, 2026-08-24, 2026-09-03, 2026-09-07 and 2026-09-10: reads have no
"already checked recently" option; only the outbox router keeps such memory
([fava-routing](routing.md)). Changed on 2026-10-28 and 2026-10-29
([Reusing recent relay checks](#reusing-recent-relay-checks)): a subscription can accept a recent
relay check.

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it …

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, rejecting an agent's
proposal to drop a `count()` for having no app caller. The message does not say which `count()`;
it applies to `count` here as to any public API. *Adjacent* (e2e apps).

Superseded on 2026-10-22, when the user said “complete delete the event counting `count` code from everywhere, like fava, fava-events, etc etc shouldn't support .count({ some filter ... }) -- I don't want to have support for that yet, so delete from docs, specs, readme, structs, code, etc etc etc”. `count` is no longer required.

> The main performance measure im interested in is the multiplexing of incoming events from different su subscriptions to different observers

2026-09-14 06:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (events,
product).

> huh? I dont understand.... this all sounds completely stupid to me.... a fucking filter is added from a subscription... fava.subscribe({ kinds:[0], authors:[alice]}).... while the fucking subscription is kept open the fucking thing gets the right event.... I don't understand your retarrded monday vs tuesday question, but it smells like this is more of your retarded overcomplciation shit

2026-09-14 14:07, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, answering an agent's
question on how a replaced event's removal reaches watches.

> that's supposed to fucking happen on fava-events, isn't it ???

2026-09-14 14:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, on fan-out of relay events to
readers inside the relay crate. *Adjacent* (events, relays).

> what??? so you want to keep multiple ways of receiving events.... why? what's the fucking point of this shit you want to keep? what fucking "current state" views???? MAN IM SO FUCKING PISSED OFF AT YOU

2026-09-14 14:09, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The agent then asked
whether a subscription should be only the event stream, dropping removal items and current-state
views; the user answered:

> I DONT CARE YOU ARE NOT PROPOSING THEM! YOU ARE SUPPOSED TO MAKE THINGS /cohesive NOT ADD HACKS ON TOP OF FUCKING HACKS YOU FUCKING PIECE OF WORTHESSS SHIT!

2026-09-14 14:10, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The answer rejects
added paths without choosing between the stream and the current value; both remain (A4, A5).

> no, the only valid architecture is
>
> app says smoething like fava.subscribe(\<filter>)
>
> for the event filling part (i.e. not for the "use these relays in this way, execute these filters in this way, etc ,etc"), that subscription is registered into fava-events to get the backfill of whatever fucking matches the filter on the event store and then registers the observer shit

2026-09-14 14:25, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> it MUST be removed openspec-propose -- a store is required

2026-09-14 15:18, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, on a separate relay-to-reader
event path for consumers without a store. Incoming events reach fava-subscriptions only through the store and
[fava-events](events.md).

> what I want to be able to do is for an app to be able to say "let sub = fava.subscribe(\<filter>)" and be able to know when the subscription has EOSEd or been closed, events are received by the sub observer in some way, but certainly fava-relay mustn't re-relay the events from fava-events. What I want to be able to do is to say "this subscription that I wanted to execute, on what relays did it run, on whast status is it on the different relays (i.e. in some relays it might be in EOSE, on some relays it might be waiting for the relay to come online, etc) …

2026-09-14 15:23, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> … app does app.subscribe(\<filter>)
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
> event id 5 becomes the best known version of alice's kind:0 -> send it as the current best known version of that coordinate to active subscribers …

2026-09-14 15:43, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The user's own model:
the observer is registered with its filter and backfilled from the cache; each new best version
of a coordinate is sent to the matching subscribers. The message goes on with a pasted ChatGPT
answer, which is not the user's.

> why would fava-router-* talk to fava-events instead of using fava.subscribe(.... like any other caller???

2026-09-14 16:26, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Repeated at 18:37 ("THEY
FUCKING USE FAVA.SUBSCRIBE"). *Adjacent* (routing).

> there should be NO readers of relay.req() -- it doesnt send events to consumers -- they go through fava-events always

2026-09-14 18:30, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent* (relays).

> YOU JUST FUCKING LOVE ADDING DOORS TO DO THINGS IN A MILLION DIFFERENT WAYS DONT YOU MOTHERFUCKER?!?!??!?!?!

2026-09-14 18:31, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, rejecting an agent's
separate path for NIP-50 search results.

> THERE ARE NO DIRECT CONSUMERS, FUCKING NONE!

2026-09-14 18:35, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, answering whether anything
consumes relay REQ events directly.

> … if fava-subscriptions were architected properly with the fucking resource demand thing it would say something like "I need to execute this filter -- what relays do I need?"
>
> and the answer should STREAM such that the subscription thing should discover relays with the appropriate filter such that the subscription starts sending the relay.req(\<rewritten-filter-for-this-relay>)
> …
> let sub = fava.subscribe({kinds:[0], authors:[alice,bob]})
>
> sub.on('relay:add', (relay, filter) => console.log("new relay for filter "+filter+": "+relay.url));
> sub.on('relay:eose', (relay) => console.log('relay eosed'+relay.url);
>
> this is obviously not rust, but you get the idea, I should be able to do stuff like sub.relays[0].status (eosed) or sub.relays[0].filter (to see what was the filter that executed in that relay like kinds:[0], authors:[alice]), or be able to have a way to show if sub.relays[0].eosed === true
>
> this is just DIRECTIONALLLY what I'd like to see...

2026-09-14 19:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. The source of `RelayAdded`,
`Eose`, and the per-relay filters and status (Design). The code is illustrative.

> … 1.
>
> fava.query/count having the "restricted to sources" -- isn't that what .scoped() is for? that sounds like a different way of expressing the same thing which is something we explicitly dont want
>
> 2.
>
> fava.watch being a different code path, and specifically having good justification for being a different code path is a bug; what fava.watch provides should be directly equivalent to fava.subscribe() when the scope says to not create any relay demands. The fact that it's different hides an underlying problem in subscribe()
>
> I', not opposed to having fava.watch() but it should literally just be syntactic sugar that just sets the scope to not demand anything from relays. …

2026-09-15 07:36, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> but couldn't what's reactive be inferred? for example if I do fava.subscribe({ kinds:[1] }) then we know that filter is not reactive, if I do fava.subscribe({ authors: [ fava.session().currentPubkey() ] }) then we know that that filter is reacrtive.
>
> and some stuff is always reactive, right? like `let sub = fava.subscribe` always tells me whether it eosed or not so what's the point of having `sub.live().snapshot()` and all that shit? can't it do like sub.eosed.await or some shit like that?
>
> again, I literally know NOTHING about how all this shit works, I'm just poiting at things that look odd to me, not that you should agree

2026-09-15 09:52, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Questions, not settled.

> no, we can keep the combinators thing out

2026-09-15 09:57, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. An agent offered combinators
and accessors (`wait_true()`, `stream()`, `eosed()`, `relays()`) as a follow-up; the user
declined them.

> fava-subscriptions should also not have any network machinery; it only places a demand to receive routing, as routes come in with the per-route filter, they are placed as demands on each relay.
>
> FavaHandle should not have a "NetworkPolicy" that's complete fucking bullshit; the scope is "use relays for this or not", there is no made up "network policy".... ffs! man, life would be so much better if you fucking chose simpler solutions... I told a fucking agent that an app should be able to say "don't register any REQs on relays, just passively observe what comes in" and a fucking agent rube goldberg-machined it that simple thing into a "NetworkPolicy".... very "official sounding", very "serious".. …

2026-09-15 10:54, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> … fava-subscribe should literally just receive the damn favahandler, I dont know why you want to remove it.
> …
> `Publications::unsigned` should likely not exist -- no, it should definitely not exist.
>
> someone, perhaps fava-events, just asks to fava-publications, in the same way it asks to whatever event cache exists "hey, I have this new observation thingy with this filter, what events do you have stored that match it?" it also asks fava-publications "hey, do you have a filter that matches this thing?" and when a new fava-publication happens fava-publications sends it to fava-events accept() thing, yes, even before its fucking signature arrives. …

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. *Adjacent* (publications,
events). Master has fava-publications emit every record it holds, signed or not, on the shared sink
that fava's drain forwards into fava-events — the same path any other accepted event takes
([fava-publications](publications.md) A8; A17 here).

> no, nothing special should be in FavaHandle methods! it should all just fucking call fava.subscribe() -- ideally FavaHandle::subscribe doesn't even exist and fava.scoped({ use_relays: false }) produces some thingy that carries that whatever is called next (ie.. fava.scoped.....{subscribe,publish,sign,...} executes with whatever options were choosen in the scoped() call.
> …
> but there CANNOT be ANY logic in FavaHandle::{subscribe,publish} that is NOT in fava.subscribe. i.e. fava.subscribe or .sign or .publish, etc is what carries the logic
>
> fava-events doesn't have "pending rows" -- it just has no rows. the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field you fucking motherfcuker, stop inventing bullshit that's not needed! its a fucking event!!!!! When a signature fucking arrives and the signed event is .accept(signedEvent) again, it would just be fucking delivered to the fucking observers that are interesetd in something that matches its fucking filter!!! in the exact same fucking way that a repleaceable event arrives and observers receive "this is a better version", when a signature arrives its just sent again with the fucking signature. …

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> completely remove from everything anything related to nip-50 search; it's too early to support that …

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12` (A19).

> … Like the way I imagine this is that if I do fava.publish() (i.e. no .scoped()) then publish literally takes a FavaHandle with the default values, but .pbulish, sign, query, subscribe, etc, etc don't need to think about whether .scoped() or non-scoped() was used -- it's the same thing.

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. *Adjacent* (scope, fava).

> … fava.scoped({ sources: { exclusive_relays: [relay1, relay2], relays: false, cache: false } }.subscribe(....) -> receive events without creating any REQ demands on any relay, without loading anything from the cache, exclusively from events coming from relay1 or relay2 (i.e. since this doesnt use the cache nor generate REQ demands, the only way events would come into this subscription is when another subscription is active and new events we didnt have before in the cache are sent by the relay) …

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`, one example from the scope
design quoted in full in [fava-scope](scope.md).

### Live relays, then none

> can't the scope have a live list of relays instead?

2026-09-17 11:21, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, after an agent found that a
group crate followed changing host relays through live relay inputs. Idea.

> … NO!
>
> No exceptions; this is simpler, stop trying to be so fucking clever! if a thing is still running, it reacts to changes in the live relays, if its not live, it doesnt; stop trying to be so clever and adding exceptions to things

2026-09-17 14:44, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, rejecting an agent's rule that
finite calls sample live relays while long-lived ones follow them.

> ok, this is not fucking worth it; let's remove capability of live changing relays and simple groups should just not support that either

2026-09-17 15:01, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. This changes the two entries
above: relay inputs are fixed; only filter set fields are live.

### One event level

> why is there such a thing? "should this publication be shown locally as a not-yet-accepted Event"? that should NEVER be a question; why is that even a thing? unsigned_of? UnsignedEvent? Match:Unsigned? what is all this crap? why is any of this shit needed?

2026-09-19 07:24, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> I don't understand why all this is so complex; this should be a lot simpler, here is what I have in my mind:
>
> fava.publish(event_builder) -> goes into the publishing queue -- the event might be signed, might not be signed, regardless, it's literally the exact same code and the same structure and everything is the same
>
> there is no "pending_projection", there is no "shiould this publication be shown" -- that's always a YES!

2026-09-19 07:25, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> there is no special path for watch/query/count.... everything is the same! exceptions are ALWAYS a tell that you are overcomplicating things

2026-09-19 07:26, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> well simplify all this garbage, delete unneeded machinery -- don't leave shit behind openspec-propose

2026-09-19 07:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. An agent restated the model as
one event level: every admitted publication enters it immediately, signing and acceptance update
the same entry, and `query` reads it, `watch` follows it, and subscriptions
follow it while adding relay demand; the separate pending machinery goes. The user agreed.

> local events should only qualify if they want to publish in that relay when exclusive_relays is set -- send a subagent to $openspec-propose it

2026-09-30 13:38, Codex session `01a0f256-4726-7020-b8c7-d2b56c07d1e2`. Exclusive reads include
retained local publications only when destination intent matches; narrows the 2026-09-11 agreement.

> there are some names that are very obscure like "Core", right? a name like Core is not good because it can mean a million things

2026-10-01 07:48, Codex session `01a0f66e-9ce2-7193-9794-20567169c8a2`. The user objected to
the private subscription type `Core`; its replacement remains proposed.

> let's stay focused on the subscription/outbox thing but track the '**where should generic event-replacement rules live**' questions wherever we're tracking all these things so we don't lose sight of it

> yes, outbox router shouldn't be doing that check; wherever that check belongs, it definitely doesn't belong in a consumer, and outbox router is just consuming that data

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
An event-level consumer uses its selected events without ranking them again. The generic
replacement rule's owner remains open in [Boundaries](boundaries.md) A9.

> routers might sometimes be able to tell immediately the routing, sometimes with a lot of latency; results need to be able to be provided as they arrive without waiting for one set completion -- both for read/writes
>
> for example, if I publish an event p-tagging alice and bob it would need to be published to a subset of my write relays and alice and bob's read relays, maybe the outbox router has in an in-memory LRU my own write relays, so it can tell that immediately. alice's relay list is not in memory but it's in the cache, so when it queries fava-subscriptions for kinds:[10002], authors:[alice,bob] the 10002 of alice comes immediately served from the cache, so it coems quickly. Bob we don't have so maybe it needs to REQ on the outbox-configured relays, so it will be far slower than the other two.
>
> Just because receiving the 10002 of bob is slow doesn't mean we need to hold up the publishing to my write relays or the selected alice's read relays

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent to [fava-routing](routing.md) and [fava-publications](publications.md): read demands also use
destinations as discovered, without waiting for the route's final set. The cache arrangement is
an example, not a new subscription cache mechanism (A11).

> > Observe forged-event totals through Relay
>
> yes, $simplify this -- makes sense. Dont' say it as "forged", the term should be invalid_events()

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent to [fava-relay and fava-relay-pools](relays.md): subscriptions observe each `Relay`'s total once and report it as
`RelayReply::invalid_events`, replacing the observation through each held Req.

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent to [fava-scope](scope.md): the exclusive set determines read relay demand and suppresses
router requests, while attribution from either set qualifies. No routing parameter remains. The
read mixing rule was dropped on 2026-10-28: an exclusive set clears on-relays and is the whole
admission ([fava-scope](scope.md) A22).

> right, so in that sense "RetainedEvents" is a too narrowly defined concept; fava-subscriptions multiplexer doesn't care what's the source of an event coming in; so in whatever mechanism an event that comes from wire -> fava-relay -> ..... -> fava-subscriptions and then gets multiplexed into the relevant observers, then the event cache should behave in the same way; not a different "Retained" event type... it's just an event being loaded from a place, isnt it?

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
The user corrects the proposed `RetainedEvents` input: the cache also supplies ordinary events
for multiplexing to interested observers. This does not select a replacement input API.

> whether a relay eose's before the cache serves the event it had it doesn't matter, an event comes in from some source, most likely the cache since it would be way faster, if the relay sends a different event with a higher created_at on the same coordinate then a replaced event is issued to the observer. This is pretty obvious; there is no "composed read finish" -- events are just streamed into the observer as they arrive.

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. Rejects a drafted
"composed read finish" gate for the open source-neutral contract (A31): there is no state that
waits for matching, cache or app consumption to finish before a relay's EOSE is reported (A8). A
live observer keeps receiving source observations and ordinary coordinate replacements (A4,
[fava-events](events.md) A6) as they stream in, from whichever source (commonly the cache, as the
faster path, an example, not a measured guarantee) delivers first. This rules out one candidate
design for A31's reconciliation; it does not by itself choose the source-neutral input contract.

> Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-17, current conversation. The user authorized the supplied "Remove separate ephemeral-event
handling" plan: ordinary record snapshots and their retained subscription lifetime also cover
ephemeral records; the separate occurrence wrapper is removed.

> … weather reads may bypass reading from the event store -> we can remove that, but we must have a way of saying that querying the relay for live data must be done, for example an app might say "give me alice's **current** kind:0" which must query the relay regardless of whether we already have alice's kind:0 in the cache …

2026-10-17 10:53 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Available cached matches do not cancel explicitly
requested relay work.

> … fava-subscriptions -> receives observations that place should place demands on relays, uses routing to gather routes, manages adding/removing subscription demands on a per-relay basis.

2026-10-17 11:26 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The user
split relay-demand ownership from observation multiplexing. At 12:43 they confirmed event changes
go to fava-observations, not fava-subscriptions, and fava-observations owns final matching and selection
([fava-observations](observations.md)).

> I want the core crates (fava, subsc, publications, observ..., etc, etc) to have this stuff

2026-10-18, current conversation. `fava-subscriptions` ("subsc") is named explicitly; it is the
pilot for giving every public symbol its own Rustdoc and real doctest (A34).

### Type rename

An agent proposed renaming five owner types the way `Events` became `FavaEvents`, among them
`Subscriptions` → `FavaSubscriptions`. The user agreed:

> fix them via subagents

2026-10-21, current Codex conversation; exact session and time unavailable. The Rust type
`fava_subscriptions::Subscriptions` is now `fava_subscriptions::FavaSubscriptions`. This renames
the type only; behavior is unchanged.

### Whether a subscription caught up

> we are doing this exercise also to model what the fava crates dsl should look like; so whatever is unconfortable here is feedback to improve the fava crates

2026-10-28, via the coordinating session; exact session and UTC message time unavailable. Said
of reshaping the e2e REPL's objects to expose fava's public methods one to one
([e2e-apps](e2e-apps.md) A66). Every e2e app walked `requests()` and each request's `progress` to
learn whether a subscription had caught up; told so, the user approved making it a fava change
(A35).

> I'm more and more inclined to think that a single eose() is not justified, as it masks things that shouldn't be masked

2026-11-02, Claude Code session (exact id and UTC time unavailable). This changes the earlier
approval of a single rolled-up `eose()` (A35, now removed): consumers hear each relay's
conversation instead (A35, A43).

> eose() stuck at Waiting is NOT acceptable

2026-11-02, same session. Said of `eose()` (A35). A subscription whose relays are all skipped
reports each through `on_skipped` (A43).

> don't call it on_frame -- call it on_event_seen() which provides the event id and the relay it was seen on

2026-11-02, same session.

> on_closed -> yes

2026-11-02, same session. The user's answer on a callback for a relay closing a request (A35).

> Maybe on_skipped?

2026-11-02, same session. Of a callback for a relay that is not asked because a recent check
covers it (A43).

> worker; on_skipped can repeat

2026-11-02, same session. `on_skipped` runs on the `fava-events` worker and can run again (A43, A45).

> let's KISS; no special treatment for late joiners; they get EOSE immediately

2026-11-02, same session. A request that joins a relay subscription already past `EOSE` is told at
once and sees only later frames ([fava-relay and fava-relay-pools](relays.md) A46).

> .start() determines that whatever was provided via all the chained-methods should start taking effect; nothing happens until .start() is called!

2026-11-02, same session. The subscribe call is a builder; see A41 and [fava](fava.md) A23.

> fava-feed should proviade a "don't group me with other subsciptions" and that's it, something like subscribe(....).groupable(false) -- so fava-feed is never "late-joining"

2026-11-02, same session. A41, [Feed](feed.md) A3.

> IF A CALLBACK BLOCKS FOREVER THE DEV SHOULD FUCKING FIX THE CALLBACK

2026-11-02, same session, as relayed by the coordinating session. No guard against a callback
that blocks (A47).

> no more questions; any gaps solve them and implement, cleanly and completely and comprehensively ... don't let bikeshedding creep in, use common sense

2026-11-02, same session.

### Observation backfills and continued delivery

> of course not!!! a limit:20 means "give me up to 20 stored events", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. fava-observations owns backfill-only limits and live event results; fava-subscriptions
reports relay progress. EOSE does not finish or gate the live observation.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

> "relay facts" is another stupid fucking bullshit term

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The wording correction and illustrative event shape are recorded in
[Product](product.md#event-terminology).

### Incremental observation delivery

> … why don't we we just tell the consumer "yo, this new event arrived", "yo, this event id x is deleted, remove it", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things

2026-10-22, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. The complete correction and subsequent approval are recorded in
[fava-observations](observations.md#incremental-event-delivery). Event delivery remains there;
fava-subscriptions retains relay demand and progress without collecting selected events.

### Ending a held subscription

> I think subscriptions need a close() to be explicit, so that a demand on a subscription can close at any point, even if the thing is still refed in memory

2026-10-28 12:58, Claude Code session `4ed5a496-1d85-48f1-9b3e-c63d68aac70a`. An agent then
asked what close ends: (a) only the relay REQs, the subscription still reporting matching events
that reach the event cache by other means, or (b) everything: REQs released, events stopped, no
requests left, EOSE reading closed.

> I think we should have a close() for option a and a stop() for option b

2026-10-28 13:00, same session. Both end this crate's relay demand (A36); `stop()` also ends the
observation ([fava](fava.md) A24).

### Reusing recent relay checks

> is there a way to express a subscription that checks the relays only if we haven't asked the relay in the past x time?
>
> for example
>
> t+0: sub1 = req kinds:0, authors:[alice]
> * fava checks cache: no matching event
> t+1: relay1 sends event1 and sends EOSE
> t+5: sub1 is closed
> t+5: cache marked event1 seen at t+5 (since any replaced event of event1 after EOSE and before we closed sub1 would have been sent to us)
> t+10: sub2 = req kinds:0, authors:[alice] if last_check > 7
> * fava checks cache: matching event, provide back to the observer
> * cached event found at t+5. 10 (when sub2 asked for the event) - 5 (when we know we had the best version relay1 had at that time) > 7 (what sub2 expressed it was willing to tolerate as "staleness") -> don't ask relay1 for a new one

2026-10-28 12:26, Claude Code session `e04fdd86-f6a6-4458-91a2-52ebb55e603a`. An agent answered
that nothing does this, cited the 2026-09-12 decision above, noted that 10 − 5 = 5 is under 7 (the
conclusion holds, the ">" is backwards) and asked whether to reverse the decision.

> I don't think it should be fava-relay directing that
>
> it might be fava-subscriptions. Might.
>
> I'd imagine it as
>
> fava.subscribe({ kinds:[0], authors:[alice,bob,carol] }, { accepted_staleness: 3600 })
>
> alice is on r1
> bob is on r1,r2
> carol is on r1,r3
>
> *something* (dont know what should keep state yet) knows we last check:
>
> alice on r1: 10 seconds ago
> bob on r1: never checked
> bob on r2: never checked
> carol on r1: 1 day ago
> carol on r3: 1 day ago
>
> so we'd send:
> r1 req for bob,carol
> r2 req for bob
> r3 req for carol
>
> I dont think this should go on a scope tbh

2026-10-28 13:38, same session. This changes the 2026-09-12 decision above: reads get a per-call
option on `subscribe`, kept out of the scope (A38–A43). *Adjacent* ([fava-relay and
fava-relay-pools](relays.md), [fava-scope](scope.md), [fava](fava.md)). An agent then asked what a
check is keyed on, whether checks survive a restart, and whether regular events would get a
`since:` instead of a skip.

> 1. I'm not sure, what do you suggest? perhaps it could be a combination of all values like kinds:[0], authors:[alice,bob], the key woulkd be 0:alice and 0:bob, for kinds:[7], #e:[1,2] the key would be 7:1, 7:2?
> 2. ideally yes, this should probably be a separate way where we store this as it's a new primitive? not sure, I'm ok with skipping making these checks survive restarts.
> 3. I think we should only support replaceable events (so yes, the kind-7 example before wouldn't go), later adding a since: would be good, but let's focus on the replaceable events for now?

2026-10-29 12:15, same session. The agent then proposed keying on the replaceable event's address,
filters that always go to the relays, and an in-memory LRU in this crate (A38, A39); the user's
reply below did not single these out. A `since:` for regular events is an idea for later, not
built.

> "fava-subscriptions removes only the covered 0:x pairs and regroups the rest into filters." wdym?

2026-10-29 12:18, same session. Asked of the agent's proposal to split a mixed filter such as
`{ kinds:[0,1], authors:[alice,bob] }`. The agent explained the split and proposed the simpler
rule: no splitting, a mixed filter is sent whole.

> yeah, I think that's fine
>
> we obviously also need to key on the relay, right? so it wuld be r1:0:alice so a check on r1 10 seconds ago doesn't affect a check on r2

2026-10-29 12:22, same session. The first line accepts no splitting (A40).

> do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes so basically I would log in, a subscription starts and remains open pulling the kind:3 of that pubkey and mapping it to the p tags basically so sub2 is a kinds:[1] and authors has all the pubkeys tagged in the kind:3 retrieved

> this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!

2026-11-03, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is unavailable. The first message asks for a
subscription whose filter field is another subscription's mapped, live result; the second puts the
mechanism at the primitive level, with `fava-follows` as a DSL over it. *Adjacent*: A16 and A25 now point to `fava`'s `LiveQuery` ([fava](fava.md) A31).

### Closing at a relay's EOSE

> we need to be able to set fava.subscrbe(...).close_on_eose() which should close the subscription when a relay responds with EOSE (instad of keeping the subscription open). Ideally at the relay level so if the subscription is sent to 3 different relays, if relay1 EOSEs immediately and relay 3 takes more time, relay1 closes it without relay3 making relay1 wait.
>
> give me a through and clean proposal on how this would be implemented and where

2026-11-07; session id and exact message time unavailable. Asked next:

> nested subscriptions could also hva their own .close_on_eose() if the app chooses that right?

An agent proposed that this crate own the release and the memory that a relay finished, because it
already owns the per-relay requests and their reconciliation, with `fava` passing the policy down
(A49). The user answered "ok, fine". Answered by A49. *Adjacent*: [fava](fava.md) A54.

### Router access to live subscriptions without routing

> yeah, I think routers shouldnt need to ever use other routes; what I wanted was for routers to not need to reimplement access to cache, live subscriptions, talking to relays; all the underlying machinery that comes from fava-events,observations,subscriptions,cache etc etc

2026-12-03 09:50, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`. *Adjacent*
([fava-routing](routing.md) A39, [fava](fava.md) A58): at 10:06 UTC in the same session, the user
selected Option B (strict bottom-up runtime DAG with no `WeakFava`), placing `fava-subscriptions`
below `fava-routing` so routers can reuse live subscriptions without retaining `FavaRouting` or
invoking routing. Answered by A51.

## Assumptions

- A51. **`FavaSubscriptions` sits below `FavaRouting` with routed and unrouted entry points
  (2026-12-03; pending implementation; amends A41).** `FavaSubscriptions` no longer stores a
  `FavaRouting` handle: `FavaSubscriptions::builder(relay_for, settled)` drops the `routing`
  parameter. One shared internal implementation serves two entry points:
  - `FavaSubscriptions::subscribe(&self, input: SubscribeInput, routing: &FavaRouting) -> RelayRequests`:
    passes `input.scope.uses_routers().then(|| routing.clone())` into the shared path, so routed
    subscriptions use `routing` while fixed-relay / unrouted subscriptions (`!scope.uses_routers()`)
    never retain `FavaRouting` in their refilter task.
  - `FavaSubscriptions::subscribe_unrouted(&self, input: SubscribeInput) -> RelayRequests`:
    passes `routing: None`, serving router-initiated subscriptions (`RouterContext::subscribe`,
    [fava](fava.md) A58) with the same recent-check memory, hooks, `close_on_eose`, and refiltering
    and zero dependency on `FavaRouting`.

- A50. **Backfill completion (2026-11-25, agent design).** A subscription with
  `close_on_eose` exposes pending, no selected relays, or completed initial reads.
  Completion uses the routing owner's finished state and every selected relay's recorded
  coverage for the current filters. It follows delivery of the corresponding event changes.
  The signal does not open another subscription.

- A49. **`close_on_eose` releases a relay's request at its `EOSE` and remembers it finished
  (2026-11-07, agent design; the user's words are above and in
  [the ledger](../EXPLICIT_REQUIREMENTS.md)).** `SubscribeInput::close_on_eose` (default `false`)
  makes each relay's request end at that relay's `EOSE`, on its own, with no wait for any other
  relay. `fava-relay` already reports each `Req`'s `EOSE` and sends the wire `CLOSE` when the last
  holder drops, so nothing changes there: a `REQ` another subscription holds stays open, and
  independent subscriptions stay independent.

  - **Release.** The `EOSE` hook runs the app's `on_eose` first, then ends the relay's request if
    it is still the one that hook belongs to and its progress reads `eose`. Each `Req` carries its
    own token, set after the app's hook ran, and a `Req`'s filters never change: with this option a
    held relay whose sent filters change gets a new `Req`, opened before the old one is dropped (a
    shared wire `REQ` stays open), and the old one's late hook finds no matching entry. A late
    joiner past `EOSE` can hear its hook before its `Req` is stored: after storing, the opens whose
    hook already ran and whose progress reads `eose` are released at once; one whose hook is still
    queued stays held and its hook releases it. A `CLOSED` reply does not release (the request
    keeps its reconnect recovery), and a reconnect before `EOSE` retries the unfinished request while a finished one is
    not recreated. The observation stays open: only the relay demand ends, and `stop` stays
    explicit.
  - **Finished work.** The subscription remembers the filters it holds now (the revision) and, per
    finished relay, what it wanted from that relay (routed, before `accepted_staleness` narrows it).
    Other filters start the memory over, so A, then B, then A asks for A both times; no history of
    earlier filters is kept. Within one revision a refresh (a route change)
    does not ask a finished relay again, and does not tell `on_skipped`, when it is wanted with
    equal filters, including a relay the route dropped and brings back. A relay wanted for
    different filters than it finished is asked again, and a relay not yet wanted is asked when it
    appears. Without the option none of this is kept.
  - **`requests()`** lists the relays still being asked; it has no completed state and the crate
    adds no global "everything finished" signal.
  - Known limit: the memory is in the subscription, not shared; a second subscription with the
    same filters asks again unless `accepted_staleness` covers it (A38–A41).

- A48. **A filter that matches nothing is not sent (proposed 2026-11-02, awaiting the user).** A
  filter for which `FilterSnapshot::matches_nothing()` holds ([fava-primitives](primitives.md) A19: a
  present, empty `ids`, `authors`, `kinds` or tag set) is left out of the routed and sent request;
  a request left with no filters is the zero-filter request, with no route and no REQ. A28's
  sentence on an explicitly empty `authors` field is replaced by this.
  A9–A10 describe a `LiveFilter` and `Request` of this crate that master has not had since
  2026-10-13; [fava](fava.md) A32 replaces them with the app's `Filter`
  handle, which feeds this crate the same `Live<Vec<FilterSnapshot>>` it takes today.
- A47. **A callback that blocks (the user, 2026-11-02, quoted above).** This crate adds no guard,
  timeout or queue for hooks; a hook that never returns stalls the `fava-events` worker.
- A46. **Hook lifetime (2026-11-02 agent decision; implemented).** The hooks live on the
  subscription's demand and follow it through refilter and routing: each relay's `Req` is opened
  with options that call them. They hold the subscription weakly (`Callbacks` keeps a `Weak` to
  its owner), so no reference cycle exists, and a handle is made for a call by upgrading it; a
  call after the owner is gone does nothing. `close()` sets a flag first, so a hook still queued
  behind the worker is not called, and drops the `Req`s with their callbacks. A hook can call
  `close()`; a check for a `Req` that had EOSE is still recorded then, because the relay sets the
  progress and releases its locks before it calls the hook (relays A45). The handle exists
  before the first request opens: the owner is built before `refresh` runs, so the hooks receive
  it from the first call on.
- A45. **Hooks, and who adds what (2026-11-02 agent decision; implemented).**
  `on_event_seen(handle, event, relay)`, `on_eose(handle, relay)`, `on_closed(handle, relay,
  message)` and `on_skipped(handle, relay)` run on the `fava-events` worker (`on_event_seen` as
  the continuation of its event, the others through `settled`), all in one order: each after the
  event it concerns was handled, `on_eose` after that relay's
  answer reached the observation's `on_change`. `fava-relay` records no answers
  ([fava-relay and fava-relay-pools](relays.md) A44, A45), `fava-events` learns nothing about
  requests, and this crate keeps no record: it adds the relay URL and the handle and calls the
  hook. `on_event_seen` hears the verified event of each frame, repeats included (the held copy),
  and nothing for an event that is invalid, deleted or expired ([Relays](relays.md) A50, which
  replaces "valid and invalid events" and the id). It hears every frame of every relay
  subscription the request references, so a broader open REQ that covers this one delivers events
  outside its filters, and an event can be heard twice from one relay ([Relays](relays.md) A56). `FavaSubscriptions::new` takes the `settled` callback of the same
  `FavaEvents::input()` the relays got.
- A44. **Per-request conversation instead of a rolled-up fact (2026-11-02, the user's quotes
  above; implemented).** `RelayRequest::progress` is the relay's `ReqProgress { state, eose }`.
  The oldest-`created_at` field is gone; consumers that need a position keep it themselves from
  `on_event_seen` ([Feed](feed.md) A4). Per-request facts reach the app as hooks (A45) and as
  `progress`; this crate adds no second copy of either.

- A43. **A skipped relay (2026-11-02, the user's "Maybe on_skipped?" and "worker; on_skipped can
  repeat"; implemented).** A relay that is wanted but gets no `Req` because A40 covers everything
  wanted from it is skipped. `refresh()` collects the skipped relays while it holds the demand
  lock and, after unlocking, queues `on_skipped(handle, relay)` for each through `settled`, so it
  joins the order of A45. It can repeat: every refresh that still skips the relay reports it
  again, and a later refresh can ask the relay after all (a check aged, the filters changed). A
  relay that is only partly covered is not skipped; it is asked for the rest. `requests()` lists
  only the `Req`s held.

- A42. **Open REQs and what the observer sees (2026-10-29 agent design; implemented).** A
  `Req` still held records nothing, even past EOSE (A39), so a subscription opened meanwhile asks
  for the pair itself. Whether that writes a second REQ is fava-relay's covering ([fava-relay and
  fava-relay-pools](relays.md) A8; the user, 2026-09-09: "the second query would not execute at
  all, it would just increase the "refcount""), and the new subscription keeps that relay's live
  updates after the first one closes. A narrower filter that an open REQ covers writes nothing
  (relays A8). Skipping a relay changes
  only what is asked: the observation backfills from the event store (A20) and keeps receiving
  matching events from every source. A subscription that skips a pair whose event the store has
  lost shows nothing for it; the store is a cache ([fava-event-store](event-store.md)).

- A41. **One plain input, and the builder in `fava` (2026-11-02, the user's ".start() determines
  …"; implemented).** `FavaSubscriptions::subscribe` takes one plain `SubscribeInput`; `fava` owns
  the builder ([fava](fava.md) A23). The user's staleness option is a field of it (2026-10-29,
  "second method", replaced), and `groupable` is another.

  ```rust
  pub struct SubscribeInput {
      pub filters: Live<Vec<FilterSnapshot>>,
      pub scope: ResolvedScope,
      /// How old a relay check may be for that relay not to be asked again; `None` asks always.
      pub accepted_staleness: Option<Duration>,
      /// `false`: every request has a relay `REQ` of its own (relays A47). `new` sets `true`.
      pub groupable: bool,
      pub hooks: Hooks, // on_event_seen, on_eose, on_closed, on_skipped (A45)
  }

  impl FavaSubscriptions {
      pub fn new(routing: FavaRouting, relay_for: Arc<RelayFor>, settled: EventSettledCallback) -> Self;
      pub fn subscribe(&self, input: SubscribeInput) -> RelayRequests;
  }
  ```

  `SubscribeInput::new(filters, scope)` asks always, shares requests and hears nothing. Staleness
  is not a `Scope` field: the user ruled that out (2026-10-28 13:38, above), and a scope also
  carries the signer and relay sets that publishing uses, where staleness means nothing.

- A40. **Narrowing a relay's filters (2026-10-29 agent design; implemented).** With
  `accepted_staleness: Some(d)`, `refresh()` narrows each relay's wanted filters (A11) before
  opening or moving that relay's `Req`. A key is covered on a relay when its latest check there
  is at most `d` old. An author leaves a
  filter when the filter yields a key for every one of its kinds and every key it yields for that
  author is covered. A filter with a kind that yields no key, such as `kinds:[0,1]`, keeps every
  author and is sent whole; a filter is never split. A filter with no author left is dropped, and
  a relay with no filter left gets no `Req`. A pair the subscription already holds on that relay
  stays (A12). The user's example, one hour accepted:

  ```
  wanted   r1 { kinds:[0], authors:[alice,bob,carol] }   r2 { kinds:[0], authors:[bob] }   r3 { kinds:[0], authors:[carol] }
  checks   r1:0:alice 10 s ago; r1:0:carol, r3:0:carol 1 day ago; bob never
  sent     r1 { kinds:[0], authors:[bob,carol] }         r2 { kinds:[0], authors:[bob] }   r3 { kinds:[0], authors:[carol] }
  ```

  Narrowing runs when `refresh()` does, on a filter or route change. A skipped pair is not asked
  later just because its check ages past `d` while the subscription stays open: nothing polls.

- A39. **Recording checks (2026-10-29 agent design; implemented).** fava-subscriptions records
  a check when it stops holding filters on a relay: it drops that relay's `Req` (the relay is no
  longer wanted, `close()`, the last drop) or moves it to other filters with `Req::set_filters`.
  If the `Req`'s progress reads `eose: true` at that moment, every key its old filters yield is
  recorded on that relay at the current time. From EOSE to close a newer version would have been
  sent, so the observation is complete at close time (the user's "since any replaced event of
  event1 after EOSE and before we closed sub1 would have been sent to us"). A `Req` without EOSE
  on its current connection records nothing; a reconnect resets EOSE. Every subscription records,
  whether or not it accepts staleness. The checks are in memory in `FavaSubscriptions`, shared by
  every subscription it opens: an `lru` crate cache holding each key's latest check time. A
  restart loses them, and an evicted key is asked again. The bound is configurable, default
  100,000 keys (the user, 2026-10-29: "LRU configurable; 100k is a good default"). The outbox
  router's 1,000 ([fava-routing](routing.md) A14) counts pubkeys; these keys count relay × kind
  × author, so 500 follows' profiles on about 3 relays each is already 1,500 keys. At about 100
  bytes a key, 100,000 keys is about 10 MB. No configuration surface existed in
  `FavaSubscriptions` or `Fava`, so the setting is `FavaSubscriptions::with_recent_check_capacity`
  and `Fava::with_recent_check_capacity`. Times are `tokio::time::Instant`.

- A38. **Recent relay check keys (2026-10-29 agent design; implemented).** A check is keyed on
  the relay URL and a replaceable event's address: `relay:kind:author` for a kind
  `is_replaceable` accepts and `relay:kind:author:d` for one `is_addressable` accepts
  ([fava-primitives](primitives.md)). A filter yields keys only when it names `kinds` and
  `authors` and has no `ids`, `limit`, `since`, `until` or tag other than `#d`. It yields
  `kind:author` for each replaceable kind when it has no `#d`, and `kind:author:d` for each
  addressable kind and `#d` value. Other filters and kinds yield none: their EOSE does not show
  that the relay sent the latest version of each address. An addressable kind without `#d` yields
  none either: one author can have any number of `d` values, and a relay that caps its answer
  still ends it with EOSE. The user confirmed this (2026-10-29, "yeah"). A replaceable kind with
  a `#d` yields none: the filter does not ask for the latest version.

  ```
  { kinds:[0], authors:[alice,bob] }                    on r1   r1:0:alice, r1:0:bob
  { kinds:[30023], authors:[alice], "#d":["post-1"] }   on r1   r1:30023:alice:post-1
  { kinds:[30023], authors:[alice] }                            none
  { kinds:[0,1], authors:[alice] }                      on r1   r1:0:alice
  { kinds:[0] }, { kinds:[0], authors:[alice], limit:1 }        none
  ```

  The same cap applies to a filter with many authors: a relay that returns 500 of 1,000 profiles
  and then EOSE gets all 1,000 recorded, and fava-subscriptions, which sees no events, cannot tell.
  The user accepted this gap (2026-10-29: "that's a bug that we should fix at the fava-relay level,
  but we'll do that later ... if a fava-relay will send a subscription with items in a filter that
  exceed its limit it should split it in multiple REQs, for fava-subscriptions this will happen
  transparently"). The fix is future fava-relay behaviour ([relays](relays.md)), tracked as
  `fava2/fava-relay-splits-reqs-whose-filter`; this crate adds no author threshold. The key names the URL; the account never filters results (A24).

- A37. **A relay request holds its connection, not a URL (2026-10-28 agent API choice;
  implemented).** The user asked that an app know each relay's status, "in EOSE" or "waiting for
  the relay to come online" ([E2E apps](e2e-apps.md)). A relay can hold more than one connection once one authenticates ([Authentication](authentication.md) A13), so a URL cannot say which connection
  holds a REQ. `RelayRequest::relay` is the `fava_relay::Relay` the REQ was opened on, the handle
  `relay_for` returned for the URL:

  ```rust
  pub struct RelayRequest { pub relay: Relay, pub filters: Arc<[FilterSnapshot]>, pub progress: Live<ReqProgress> }

  let request = &subscription.requests().snapshot()[0];
  request.relay.url();                     // &RelayUrl
  *request.relay.connection().snapshot();  // Disconnected, Connecting, Connected or Retrying
  request.relay.connect_error();           // why its last attempt failed
  ```

  There is no URL field and no new state: a REQ waiting for the relay to come online is
  `ReqState::Pending` while `relay.connection()` is not `Connected` ([Relays](relays.md) A51). `Relay::url()` is new in `fava-relay`.
  Holding the `Relay` keeps the connection handle and no demand.

- A36. **Closing relay demand while it is held (2026-10-28 agent API choice; implemented).**
  `RelayRequests::close(&self)` releases the demand at once, however many of its values an app
  still holds: it drops every held `Req` (each drop detaches it and wakes its relay, the path a
  drop of the last holder takes), ends the refilter task, publishes an empty `requests()` and
  closes it. Hooks still queued are not called (A46). A closed value is the end; the user
  rejected an `Ended` state on 2026-09-10, quoted above. Closing is idempotent, and dropping the
  last holder closes the same way. The held map
  is `None` once closed, so a refilter already running cannot open a REQ again.
  `RelayRequest::progress` does not retain its `Req`: fava-subscriptions is the only owner of
  each `Req`, and a held progress reads closed, with its last value, once its `Req` is released.
  This replaces A28's sentence that a cloned progress observation retains its REQ.

- A35. **EOSE and CLOSED per relay (2026-11-02, the user's "a single eose() is not justified …";
  implemented).** A subscription has no rolled-up EOSE. It hears each relay's `on_eose(handle,
  relay)` and `on_closed(handle, relay, message)` (A45); the rest of a relay's state is in
  `requests()` and each request's `progress`. Both are per connection ([fava-relay and
  fava-relay-pools](relays.md) A48): a reconnect resets the request to `Pending` and the hooks
  can run again, so neither is terminal. A request that joins one already past `EOSE` hears
  `on_eose` at once and sees only the frames after it joined, unless the subscription is not
  groupable (A41; relays A46, A47). A subscription with no request to a relay, because no router
  has given one yet or a check covers it, hears nothing for that relay except `on_skipped` for
  the covered case (A43). The user asked to "know when the subscription has EOSEd or been closed"
  (2026-09-14 15:18, above); the hooks meet it per relay.

- A34. **Per-symbol Rustdoc pilot (2026-10-18).** Every public item this crate exports — `Demand`
  and its three fields, `FavaSubscriptions`, `FavaSubscriptions::new`, `FavaSubscriptions::subscribe`,
  `Subscription` and `Subscription::demands` — carries its own `///` Rustdoc: a non-circular first
  paragraph that stands alone and, where a real call site exists to adapt one from, a `#
  Examples` doctest. One mock `Transport`/`Offline` scaffold is built once, on
  `FavaSubscriptions::subscribe` (the entry point that actually creates relay demand and refilters
  it), demonstrating both an initial `Demand` and a refiltered one in that one example. `Demand`,
  `FavaSubscriptions::new` and `Subscription::demands` carry no example of their own; each points to
  `FavaSubscriptions::subscribe`'s example instead, since none can be meaningfully constructed or
  exercised without that same setup. Every doctest is adapted from this crate's own README samples
  and this crate's own `#[cfg(test)] mod tests`
  (`local_only_filters_need_neither_relay_nor_tokio_runtime`,
  `refilter_moves_held_req_and_empty_filters_release_demand`); none is invented; the three resulting
  doctests run through `//crates/fava-subscriptions:doc`. Every example uses only this crate's own public API
  (`fava_subscriptions::{FavaSubscriptions, Subscription, Demand}`) plus the test doubles
  (`Transport`, `FavaRouting`, `ResolvedScope`) its own signatures take; none adapts anything from
  `fava`'s assembly. See [Verification](verification.md) A24 for the scope this satisfies, A25 for
  the rollout order (subscriptions → observations → fava → rest) and
  [fava-observations](observations.md) A8 for the pilot's second half.
- A33. **Relay-demand owner split (2026-10-17).** fava-subscriptions owns routing, retained per-relay
  REQs and their progress, and accepts the request from fava-observations. It has no observation,
  event result map, final matcher or fava-events dependency. fava-observations owns the app-facing live
  membership and event-change callback. This replaces A28's combined owner and earlier assumptions
  assigning query selection, record queues, aggregate results or atomic record/demand
  snapshots to fava-subscriptions. Existing progress reports relay work; it is not an event-delivery
  barrier. Request and result type spellings are agent interface choices.

- A32. **Ordinary ephemeral observations (2026-10-17).** fava-subscriptions presents every kind through
  `records()` and the record level in `current()`. An extracted record view retains the existing
  subscription owner, including its fava-events observation and relay demand. No separate ephemeral
  lifetime or queue remains. This replaces A18's never-current ephemeral behavior.

- A28. **Restored thin-subscription decision (2026-10-14).** One subscription owns one fava-events
  observation, its current request inputs, its retained route, and its retained relay request
  handles. Changing inputs refilters that same observation and recomputes only relay demand.
  Its resolved cache choice and admitted-relay projection pass unchanged to fava-events' one selection
  and observation path; fava-subscriptions performs no second admission or matching step.
  Explicit and routed filters for the same relay are unioned. fava-subscriptions only states the
  wanted filters per relay: it opens a `Req` for a relay it does not hold, calls `Req::set_filters`
  on the one it holds (fava-relay decides what that does on the wire, including nothing for equal
  filters), and drops the `Req` of a relay no longer wanted. A held relay's progress observation
  stays the same live value across a filter change (user, 2026-10-26: "having fava-subscriptions
  deciding when fava-relay needs to replace filters is wrong").
  `Subscription::sample` captures the selected-record capture, current demands and each demand's
  already-armed progress cursor plus frozen progress capture under that subscription's transition
  lock. Consumer predicates and waits run only after the lock is released, so they cannot combine
  records and demands from different applied transitions or miss progress after the frozen read.
  Derived records and the outer demands observation retain that whole owner until
  the final outer handle releases it. A cloned demand progress observation retains nothing; it
  reads closed once its REQ is released (A36). A CLOSED REQ remains
  its own progress result while a still-open route keeps discovering other relay demand.
  A zero-filter request is the owner's no-read representation: it selects no fava-events records and
  holds neither a route nor a relay REQ. A `FilterSnapshot` whose `authors` field is explicitly empty keeps
  its own meaning (proposed to change: A48).
  This replaces the removed pre-event-core consumer state machine; no matcher or domain forwarding
  path is restored.

- A1. The three reads are `query`, `watch` and `subscribe`, on `Fava` and `FavaHandle`
  (both through `FavaSubscriptions`). `query` takes fixed `&[FilterSnapshot]` and returns at once;
  only `watch` and `subscribe` take a `Request` with live fields and stay open.
- A2. **Historical result carrier, replaced by A33 and fava-observations A12/A15.** Every result was an `EventRecord` (since deleted for `EventWithRelays`): one `Event` and a relay map — `None` for an
  intended relay, `Some(timestamp)` for one that observed it ([fava-events](events.md)). There is no
  signed/unsigned result variant.
- A3. **Historical read ownership, replaced by A33 and the 2026-10-21 limit correction.**
  fava-observations owns result ordering and selection. Ordinary queries apply each filter's
  limit. Observation limits bound stored backfills only, and matching live
  arrivals continue beyond them ([fava-observations](observations.md) A13–A14).
- A4. A subscription is read two ways: `next()`, a stream of `Item`s, and `live()`, a
  `Live<Results>` current value. The items are `Event(EventRecord)` (historical type; entered or changed),
  `Removed(EventId)` (deleted, replaced, expired, or no longer selected), `RelayAdded { relay,
  filters }`, `RelayRemoved(relay)`, `Eose(relay)` and `Closed { relay, message }`. A reader's
  first items are every current record and the current relay results.
- A5. `Results` has `events` (an `imbl::OrdMap<EventId, EventRecord>`; historical type), `relays` (per relay: the
  narrowed filters asked there and a `RelayStatus`), an aggregate `eose` flag and `error` (the
  last event-level read failure, until a read succeeds).
- A6. A relay's `RelayStatus` is `Pending`, `Active` or `Closed(message)`, folded from the states
  of the REQs the subscription holds there: Closed when none is open, Pending when every open one
  is unwritten on the current connection, Active otherwise. EOSE is a flag beside it
  (`RelayReply::eosed`, A7), true when every open REQ has eosed; a Closed relay is not eosed
  ([fava-relay and fava-relay-pools](relays.md) A29).
- A7. `RelayReply` carries `filters`, `status`, `eosed`, `closed` and `invalid_events`. `closed` is the last CLOSED message from
  the relay even while another REQ is open there, which `status` does not carry. `invalid_events` is the
  relay's lifetime count of events that failed id or signature verification ([fava-relay and fava-relay-pools](relays.md) A36).
- A8. **Historical aggregate, replaced by A35.** The aggregate `eose` is true when the subscription asks no relay, false while its held
  relay demand has not caught up with the current request, and otherwise true when every routed
  relay has eosed or is Closed. A relay's `Eose` item comes once it sent EOSE for every REQ the
  subscription holds there, after every event it sent before that EOSE. Every read of the
  results (and a new reader's first items) shows the relay replies folded from the REQ states
  read by the same pass that drained the events, never from a later read of those states: a
  later read can show an EOSE whose preceding events the shown records lack (found by
  `/query wait` and `/relay sent` in the explorer E2E, where a record already held from a
  publication gained its relay source after `eosed` read true). This aggregate flag reports what
  the routed relays have said; it does not finish, close or gate the observer, which keeps
  receiving matched events and coordinate replacements from any source before, at and after it
  reads true (2026-10-09, above: no "composed read finish").
- A9. `LiveFilter` takes live sets (`Live<BTreeSet<_>>`) for `ids`, `authors`, `kinds` and any
  single-letter tag. A live field replaces the filter's own value for that field; a union is
  built as one live value. A filter whose live set is empty matches nothing and opens no REQ.
- A10. `Request` is filters (any one matches). It names no relays, account or cache choice; those
  come from the scope. `fava.subscribe` takes a `Filter`, `LiveFilter`, an array or `Vec` of either,
  or a `Request`. The NIP-19 `event_references` half was removed on 2026-10-26: no caller used it and
  no router read it ([fava-primitives](primitives.md) A15).
- A11. A subscription's relay work is exactly the demand it holds: one route for its current
  request, and one REQ per (relay, filter) pair that request wants, taken from the scope's
  fava-scope's explicit work set and, without exclusivity, the route's destinations with their
  narrowed filters, less the pairs a recent check covers when the subscription accepts one (A40). Each
  newly discovered destination starts its REQs without waiting for the route to finish or for
  another pubkey's lookup. Each REQ is taken from the relay pool with the scope's account.
  Combining, covering and sharing REQs
  on a relay is [fava-relay and fava-relay-pools](relays.md)' work.
- A12. When a request changes it is routed again. Every REQ the new request wants is held before
  any unwanted one is released, with no timer between; a REQ both want is kept. While a request is unchanged,
  its route only grows.
- A13. A REQ the relay closed is not asked again while the request still wants that filter; if
  the request stops wanting it and later wants it again, it is asked again.
- A14. Read observations with equal inputs share one core: equal filters, resolved
  options and owners; live inputs compare by handle identity (a closed live value by value). Each
  reader keeps its own queue.
- A15. A reader keeps at most one unread change per event id, a later change replacing it; relay
  items are all kept in order. A stalled reader delays no other reader and no acceptance.
- A16. `SubscribeBuilder::flat_map(f)` maps each selected event to values with a closure and keeps
  a value while at least one selected event gives it; the result is a `LiveQuery` that goes into a
  filter field or is started to read the set ([fava](fava.md) A31). The fold is
  `fava_observations::mapped` ([fava-observations](observations.md) A19). The first version,
  `Subscription::flat_map`, started eagerly and could not inherit a scope; it was deleted with the
  old subscription core (2026-10-13) and its replacement is this one. In NMP the user agreed to a
  non-closure mapping (2026-08-12), where an FFI was involved; fava2 has none.
- A17. A publication's event, with the relays that accepted it, is emitted on the shared sink from
  admission, on signing and on each new acceptance; fava's drain forwards it into fava-events, which holds that
  event and does the one combined selection every read shares ([fava-publications](publications.md)
  A8, A38). A relay accepting the event is what admits it to an exclusive read
  ([fava-scope](scope.md) A6); a destination found later changes nothing for reads.
  An unsigned event carries an absent signature: `fava_primitives::Event.sig: Option<Signature>`
  holds `None` before signing ([fava-primitives](primitives.md) A2, [fava-signer](signer.md) A9,
  [fava-publications](publications.md) A4); there is no all-zero marker. The user asked for an
  event with an empty signature (2026-09-15) and earlier preferred null, "" or "signature-pending"
  to an all-zero value (2026-08-12); neither quote specifies this exact representation. Signing changes that record's signature, not its id. When an accepted copy of the
  same id exists, the accepted event wins and their relays combine. fava-publications' records reach the
  level through that same drain, not a direct read of fava-publications; the user's 2026-09-15 11:27
  words had fava-publications send each new publication to `Events::accept` before its signature
  arrives, and the 2026-09-19 agreement does not say which path.
- A18. Replacement, deletion (NIP-09) and expiry (NIP-40) apply to the whole level; an expired
  record leaves every open read.
- A19. `fava_primitives::FilterSnapshot` has no NIP-50 `search` field ([fava-primitives](primitives.md)
  A12), so no app read searches and nothing strips one. The store's suite and benchmark have no
  `search` case ([fava-event-store](event-store.md) A21).
- A20. `subscribe` and `watch` return with the current records already readable, for every
  store. The user left this "up to the cache" (2026-09-11).
- A21. Dropping the last holder of a subscription, and of every value derived from it, releases
  its REQs and route at once, not through a task or timer. `close()` does the same while it is
  still held (A36).
- A22. All three reads (`subscribe`, `watch`, `query`) fail only with `EventStoreError`;
  there is no `SubscribeError`. `FavaSubscriptions::subscribe` and `watch` always take
  the canonical `ResolvedScope` (no copied options), and the crate exports no timing probe.
- A23. `watch` is `subscribe` with relay work disabled, whatever the scope; `query`
  opens the same level without relay work and drops it. All three run through one
  `FavaSubscriptions::open` path.
- A24. The scope's account is used only to choose a relay connection, the one authenticated as
  that account or else the unattributed one ([Authentication](authentication.md) A12); it never
  filters results.
- A25. A live set built by its own call (a `Live` from another subscription's `start()`) keeps the
  scope it was started with ([fava](fava.md) A34). A `LiveQuery` in a filter field is a description,
  not a started set: the subscription that reads the filter starts it under its own scope
  ([fava](fava.md) A31, A38). This meets the user's requirement that the scope reaches the nested queries.
- A26. Pagination is built above subscriptions, in [fava-feed](feed.md). The user excluded it
  from the first API contract on 2026-09-07 and asked for it again on 2026-10-29 ("a wrapper to
  consult a feed of events … pagination"); this changes the 2026-09-07 ruling. A subscription
  keeps no cursor and never rewrites a sent REQ: a page is a further subscription.
- A27. Observing several requests as one feed (2026-08-24) is `fava-feed`'s `Feed` over several
  `Source`s, each a `Scoped` handle with its filters ([fava-feed](feed.md)); `fava-subscriptions`
  has no multi-request type.
- A28. Results do not say which router chose a relay; the user's 2026-09-10 "cherry-on-top" wish
  for a runtime explanation is not built ([fava-routing](routing.md)).
- A29. A subscription has no authentication status of its own. A REQ the relay answers with
  `auth-required:` waits in the relay while authentication can still happen and continues once
  the connection authenticates, with no app action; if authentication is declined or fails, the
  relay reads `Closed` with the relay's message ([Authentication](authentication.md),
  [fava-relay and fava-relay-pools](relays.md)). Whether a read should see authentication as a relay status is Open in
  [Authentication](authentication.md) A18.
- A30. Open: the user objected to the internal name `Core`, also called "core" in A14 and
  Sharing and readers. No replacement has been chosen; naming recommendations are in the
  [audit](../notes/naming-audit.md).
- A31. Open: the source-neutral subscription input contract, following the user's 2026-10-07
  correction that events loaded from the cache and other places are ordinary events, not a
  different retained-event type. The proposed publication-specific public boundary is not a
  chosen design. Current source-specific observation paths below remain to be reconciled. Ruled
  out for that reconciliation (2026-10-09, above): a "composed read finish" that gates reporting a
  relay's EOSE on matching, cache or app consumption finishing first.

## Design

### Network demand

fava-observations owns the app's filtered records. When the operation enables relay work, it asks
fava-subscriptions to retain the filters under the resolved `Scope` via either
`FavaSubscriptions::subscribe(input, &routing)` (app operations) or
`FavaSubscriptions::subscribe_unrouted(input)` (router operations; A51). `FavaSubscriptions` stores
no `FavaRouting`: it uses `fava-scope`'s explicit relay work set and, when a `FavaRouting` is
supplied and the scope uses routers, `fava-routing`'s incremental destinations. Unrouted and
fixed-relay refilter tasks retain no `FavaRouting`.

Stored matches do not suppress requested network work; a recent relay check can, when the
subscription accepts one (below). The scoped account chooses the connection (A24);
it never acts as an implicit author filter.

### Requests and progress

Fixed or live filter inputs update the requested relay work. fava-subscriptions retains a route and
the current per-relay REQ handles, acquires additions/replacements before releasing displaced
requests, and keeps unchanged demand. Route discoveries start work incrementally; another slow
destination never delays the relays already known.

The live demand projection exposes each relay (the `Relay` connection holding the REQ, A37), the
filters asked there and that REQ's own progress. EOSE and CLOSED are relay replies. Selected records and relay
progress are sampled independently, without a cross-owner transaction.

A subscription hears each relay's conversation through four hooks (A45): `on_event_seen`,
`on_eose`, `on_closed` and `on_skipped`. They run on the `fava-events` worker in one order, live
on the demand (A46) and receive the subscription's handle, which exists before the first request
opens.

### Relay work

fava-subscriptions obtains managed relays from the assembly using the resolved account. fava-relay owns
connection attempts, REQ sharing, wire frames, reconnect and AUTH. Its accepted full records go
directly to the injected fava-events input, never back through fava-subscriptions. Demand changes react to signals; nothing polls.

### Recent relay checks

`FavaSubscriptions` remembers, in memory, when each relay last finished showing
a replaceable event's address: when a `Req` that had EOSE on its connection is released or moved
to other filters, each `relay:kind:author` (or `relay:kind:author:d`) its filters name is
recorded at that time (A38, A39). A subscription opened with `accepted_staleness: Some(d)` asks a
relay only for the authors not checked there within `d`;
a filter that names anything else is sent whole (A40, A41). A relay left with nothing to ask
gets no `Req` and hears `on_skipped` (A43). The
cache supplies the skipped events as it supplies every backfill (A42).

### Release

The observation retains its network demand handle for as long as that operation needs relay
work. A relay connects or closes according to the work its own retained handles require. A
subscription that closes on `EOSE` releases a relay's request when that relay answers, and keeps
the rest (A49).

### Requested, not met by master

The user decided these; master does not do them.

- Remove everything related to NIP-50 search: "completely remove from everything anything related
  to nip-50 search; it's too early to support that" (2026-09-15 15:06). Firm. `fava_primitives::FilterSnapshot` has
  no `search` field (A19), and the event store's suite and benchmark no longer test search.
- No compatibility code: `RelayReply::eose` was documented as a "Compatibility projection" of
  `status`; it is gone (A7). Firm: the codebase "MUST remain completely free of … any type of
  code that allows for ANY type of compatibility with prior versions of fava" (2026-09-06 13:16,
  quoted in [Product](product.md), which leaves this item to this spec in its A9). `closed` is not
  a projection and stays.
