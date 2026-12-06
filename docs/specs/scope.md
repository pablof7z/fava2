# fava-scope

What an operation runs with: which session, whether it asks relays, which relays, whether routers
add relays, and which relays its results may come from. The app never builds it: each operation
builder (`subscribe`, `publish`, `query`) chains its settings and `Fava` resolves them into one
plain `Scope` when the operation starts (A28). How `Fava` is assembled is in
[fava](fava.md); what
the operations do is in [fava-subscriptions](subscriptions.md) and [fava-publications](publications.md);
how routers pick relays is in [fava-routing](routing.md); how an account answers a relay's AUTH is in
[Authentication](authentication.md).

## Requested

Messages marked *predecessor* were typed in sessions of the earlier repositories fava2 replaced;
they are quoted where they are the first statement of a direction that still holds or that a later
message changed.

> obviously it needs to have the h tag before its signed; and ideally apps don't need to carry the h tag and the target relay where it needs to publish; ideally it's integrated into however apps read from the livequery for a groups's messages

2026-07-28 15:37, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*
*Adjacent* (protocols): on master the app carries both, as the group crate's `Scope` and its
event transform (A15).

> nip29 shouldn't have a RelayScope -- we had already concluded that RelayScope was basically just an array so a simple array should be used -- didn't we agree on that? …

2026-08-17 18:50, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. *Predecessor.* A set
of relays is a plain collection, not a type of its own; restated for fava2 on 2026-09-17 (below).

> … the app says groups = nip29::group.on(['relay1', 'relay2'] (or whatever the actual code is)
> groups.publish(\<some-event-goes-here>)
>
> groups.publish is nip29 code, underlying the crate will add whatever h tag, and say "nmp, publish this event to relay1 and relay2" …

2026-08-17 20:02, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. *Predecessor*,
answering whether a group's destination is automatic or explicit. *Adjacent* (protocols): a
protocol crate supplies the relays its events must reach. On master the group crate returns a
`Scope` and an event transform that the app publishes with (A15).

> why not just have Demand( \<filter here>, relays: [ relay1, relay2 ]) and that's it? if there's no `relay` attribute then it's Auto... isn't that a lot simpler?

2026-08-17 20:13, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. *Predecessor.* The
first statement of "explicit relays, otherwise routed". The former `sources.routing` mechanism
was replaced by the 2026-10-07 answer: `on_relays` supplements routers and `exclusive_relays`
bypasses them.

> … yes, good! they should! they seem very stupid

2026-08-17 21:06, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.* An
agent said that if "empty means route it" works, separate read-routing and write-routing types go
away; the user agreed.

> yeah, WriteIntent should be able to take the relay list to publish to like nmp.publish(eventBuilderOutput, ['relay1', 'relay2']) -- right?

2026-08-17 21:11, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*

> publish(event, relays?, signer?) ?

2026-08-17 21:16, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.* Relays
and signer passed with the publish call; changed on 2026-09-10 and 2026-09-17 to one scoped call
(below).

> … apps DO need to say "sign with this fucking signer"!!!! jesus christ!
>
> capabilities (if by that you mean nip29, nip02) shouldn't be determining the author themselves, that's not DRY, nor SRP, it should be the underlying mechanism (event builder I guess?) that does that; not redoing the same fucking code in a million places. like on swift it could be nmp.follow(bob, as: alice) or nmp.follow(bob) (follow with the current account) …

2026-08-17 21:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.* An app
chooses the account per operation; without a choice the current account is used. Protocol crates
do not pick the author themselves.

> "Reacting inside a NIP-29 group breaks." => THAT'S TRUE -> WE NEED THESE EVENTS TO ALSO PROVIDE A NON-BATTERIES-INCLUDED-WE-WILL-PUBLISH-FOR-YOU. The publish function should be just a nice wrapper on the primitive that only constructs the event and returns it.

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor*,
answering the agent finding the user quotes. *Adjacent*
(protocols): a protocol crate's primitive only builds the event, which the app then publishes
under a scope (A15).

> app relays get read/published to when no explicit relay is provided

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*
*Adjacent* (routing): explicit relays replace routing.

> ""NIP-42 visibility is connection-scoped" yeaht that makes sense

2026-08-17 21:48, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.* The
user agreed with an agent's finding that the user quotes; the agent's message is not in the archives,
so what "connection-scoped" covered is unknown. *Adjacent* (authentication): it bears on whether
events read over one account's connection are visible to other scopes; settled on 2026-09-11
(A12).

> … current account, if we can pass an optional signer on the Demand that would make sense too to have as an option …

2026-08-17 21:56, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor*,
answering which identity is used when a relay challenges a read. *Adjacent* (authentication): the
scoped account is the read's AUTH account.

> right, but isn't there a way for queries to say "I'm good with results that have been checked for freshness in the past x time"? so that if it has been checked in the past x time it wont hit the relay again?

2026-08-23 20:02, Codex session `01a03005-91d8-7e22-9917-70b0990ed09c`. *Predecessor.* The first ask
for reusing a recent relay check; dropped from the primitives on 2026-09-12 (below).

> about with_relay_access => shouldn't that just be, default to querying from the context of the current account (if there is one), and simply overridable with something like .as(some-other-pubkey) -- equivalent to .by(\<pubkey).publish(some-eventbuilder) ? …

2026-08-30 16:02, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor.*

> how about we do .with_account(\<pubkey>) for both publishing and querying instead of .authenticated_as and .by()? or it creates implementation problems to use the same name for publishing and querying?

2026-08-30 16:07, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor.* One
account choice for reads and writes.

> This shit is unnecessarily complicated. Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account. …

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. *Predecessor.* One
way to name the account; without it, the current account. The one way became
`fava.scoped({ account })` on 2026-09-10 and 2026-09-17 (below).

> The goal is to simplify the design a lot. What’s the smallest surface that satisfies most if the cases. Less rigidity. Less surface. Less checks. A LOT LESS BULLSHIT MACHINERY TO Satisfy INSANE COMPLETELY UNREALISTIC CASES. KISS

2026-09-03 06:17, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. *Predecessor*,
about the account-selection change above. *Adjacent* (product): it applies to the whole scope
surface.

> what about freshness like "give em a kind 0 for pubkey 1, but if you already checked in the past day just give me what's cached"

2026-09-03 11:29, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor.* Same
idea; dropped on 2026-09-12.

> … routing is always skipped if the read/write is done with an explicit list of relays

2026-09-03 20:47, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (routing). Later
refined: explicit relays turn routing off unless the same scope turns it on (2026-09-17 10:09,
below).

> … * how do we efficiently multiplex such that a subscription that executed in relay1.com for a certain filter ends up being matched if another subscription retrieves events that match from another relay (assuming the first subscription didn't say *exclusively* from relay1.com) …

2026-09-03 21:22, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (events): the first
mention of a subscription limiting its results to some relays, which `exclusive_relays` does.

> … or
>
> fava.with_account(\<some-logged-in-pubkey>).publish(eventbuilder)
>
> or
>
> fava.with_account(\<my pubkey>).sign(eventBuilder)
> …
> * routing is always automatic *unless* the app specifies relays explicitly: fava.publish(builder.with_relays([relay1, relay2])) or fava.subscribe(Query(\<filter>....).with_relays([relay1, relay2]))
> * separating "ReadRelay" and "WriteRelay" as a type is kinda strange; doesn't the context tell us if we're reading or writing already? why separate it? …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The message calls these
"pseudocode!". Relays named on the builder or query changed on 2026-09-10 and 2026-09-17 to one
scoped call (below).

> … 6. I like `let alice = fava.withSession('<alice>'); alice.sign(....) or alice.publish(....)` -- I think that's a very nice DSL.
> …
> 8. Are settings/reports of queries provided at the fava.subscribe() level or at the Query() level?
>
> I.e. if I have fava.subscribe(Query::new().kinds([9999]).authors([Query::new().kinds([3])])), can I specify that the inner Query (the one with kinds:3) uses the cache exclusively and query 2 (the one with kinds 9999) uses exclusively relay a, b and c?
> …
> or maybe more like fava.using({ relays: [a,b,c], exclusively: true }) or fava.using({ using_cache: true, using_relays: false }) which would allow for something like fava.using({ relays: [a,b,c], exclusively: true, using_cache: true, using_relays: false })
> …
> IMPORTANT: these are just wild ideas, and perhaps completely NON rust idiomatic, so don't try to humor me at the expense of creating something that feels unnatural, or that will have bad architectural consequences down the line in anyway or bad performance implications or anythig like that. …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Notes on an agent's first API
exploration. A handle that carries an account and performs operations (item 6) is what
`FavaHandle` is.

> … 8. that's why I was pointing towards something more explicit or fined-grained like .scope like `fava.scoped({ .... }).query(....)` because all combinations are valid, for eexample I might say "only from relays 1 and 2 but only load from cache, don't actually ask the relays, unless the last time we asked one of the relays was 1 day ago"
>
> other examples:
>
> scoped({ with_cache: false, with_relays: true, relays: [1,2] })
> scoped({ with_cache: true, with_relays: LastChecked(3600), relays: [1,2], exclusively: true }).query({ kinds:[0], authors:[pubkey1]) -> "load from cache, but only from events that we know came from relay 1 or 2, and actually hit relays from that list if we haven't checked them for this in the past hour", so for example if in the last 30 minutes there was a REQ kinds:[0],authors:[pubkey1,pubkey2] on relay1 (regardless of whether it found something or not, just an EOSE) we'd skip the kinds:0], authors:[pubkey1] on relay1 but execute it on relay2.
>
>
> I repeat that if the stuff I'm describing here is really complex or would have bad performance implications or insane complexity we need to evaluate it and consider if its worth it, not that what I ask for should be blindly followed. …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The origin of
`fava.scoped({ … })`. Reusing a recent relay check (`LastChecked`) was dropped from the primitives
on 2026-09-12 (below), and came back on 2026-10-28 as an option on `subscribe`, off the scope
([below](#recent-relay-checks-stay-off-the-scope)); the rest holds.

> The one problem I do see is that keeping the combination of relay plus effective filter, even disregarding the authentication conditions, plus EOSE time, might get pretty hairy from memory pressure point of view. Not sure how to think about it. Perhaps queries should opt in to having this kind of thing tracked or perhaps we only actual track it when the last time checked is part of the scopes query. …

2026-09-07 09:21, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. About the recent-check idea;
replaced on 2026-09-12.

> 1. I dont like the term "freshness", any better naming? give me some proposals showing how they would look like used in the code.
> 2. for the memory budget, yes, that sounds good -- we should probably use an actual lru crate instead of implementing our own?

2026-09-07 09:26, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent proposed keeping
recent-check records across queries under a memory budget; the user agreed to the budget and
rejected the name. Replaced on 2026-09-12.

> isn't that going to get super verbose?
>
> ```
> let sub = fava.subscribe(
>   fava.scoped(Scope::new()
>      .network(Network::ReuseChecks { max_age: hour })
>      .cache(....)
>   ).query({ kinds: [1] })
> ```
>
> can't we do something less verbose?
>
> fava.subscribe(
>    fava.scoped({ relays: [1, 2], with_relays: LastCheckedOlderThan(3600), with_cache: true, only_those_relays: true })
>      .query({ kinds: [1] })
> )
>
> --
>
> before I forget to mention an aside we need to capture:
>
> * publish queue's store adapter should also serve as a cache, i.e. if I publish a kind:1 while offline and I have an active subscription, my unpublish kind:1 shouldn't be in the event cache because it might not even be signed yet (remote signer for example), but it should be in the unpublished store so that the store can also provide matching events for a subscription

2026-09-07 09:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The aside is mainly
[fava-publications](publications.md) and [fava-subscriptions](subscriptions.md); here it means reads see
retained publications whatever the cache setting (A8).

> is there a reason not to use fava.scoped().query() like I'm using in the examples instead of this fava.subscribe(Query::new()...)? I keep using `fava.subscribe(fava.query()) but I get the feeling you don't agree with it? is it a bad idea?
>
> maybe it is, I don't know.
>
> if we stick to Query::new() regardless, can't we do like Query::new().scoped( { relays: [1, 2] })
>
> so that we can do like
>
> fava.scoped({ relays: [1, 2] }).publish(builder) ?
>
> I'm just suggesting stuff, I'm not saying these are good ideas

2026-09-07 09:41, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The same scope serves reads and
publishing.

> ok but you're still ignoring the arguments I'm putting in `.scoped({ ...})` your example keeps defaulting to `.reuse_checks(), .only_those_relays()...` is these because using `.scoped({ .... }) is a bad idea or wht?

2026-09-07 09:45, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> ok, so we've converged on that -- update the file -- what else should we tackle before we make this an explicit agreed-on API contract?

2026-09-07 09:53, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent said that
`fava.scoped(Scope { … }).query()` applies its settings to the outer query while nested follow
queries keep their own scopes; the user agreed. Changed by the 2026-09-10 08:57 message below,
which applies one scope to both (met for a query in a filter field: ([fava](fava.md) A31, A38)).

> … 2. "explicitly empty relay set" => error -- empty relay set and a use_relays: true or .publish() is a failure, right?
>
> 3. "check reuse" simply means "don't create a subscription for this item if check reuse is satisfied", but it doesn't mean that *another* part of the app can't have a live query that is retrieving data -- the "check reuse" query MUST receive whatever is coming in from the matching subscription. I.e. it should be possible to show a query that never initiates any subscription on a relay but that shows stuff coming in live from other subscriptions
>
> 4. we don't need to overengineer this, but, if it's easy to implement, we could say that if an event will be published to relay 1 and the query could include results from that relay, the unpublished/unsigned event should be shown (i.e. publish to r1, query is NOT explicitly events form r2). If the query is no cached items then the event doesn't match (i.e. the publish queue store is a store after all) -- perhaps the name shouldn't be scoped({ use_cache: bool }), maybe it should be `from_stores: bool` …

2026-09-07 10:09, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Item 2's publish half is
what the 2026-09-18 14:10 message below makes an error; its read half is not what master does
(Open in A17). Item 3 is why a subscription
with relay work off still receives what other operations bring in. Item 4 is a soft idea ("if
it's easy to implement"); master differs on both halves (A7, A8). The name became `cache`
(2026-09-17 10:09).

> did I arrive at any way of saying "hit the relay for this REQ if we haven't checked the relay for newer results in the past x time"?

2026-09-10 08:50, Pi session `01a08a81-b5ea-7208-b1a8-6c39627ad594`. Asked two days before the
2026-09-12 decision above, which answers it.

> $openspec-propose capture all these things we've defined. let's also $simplify and make things in a single $cohesive verb that fava-sign, fava-publications and all this shit receives for scoping things like:
>
> fava.scoped({ with_account: 'bobsPubkey' }).publish()
>
> fava.scoped({ with_account: bob, use_cache: true, use_relays: true, relays: [relay1, relay2] }).subscribe(fava.query({ kinds:[0], authors: [fava_nip02::follows_for(bob)] }) (this scope applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and fava_nip02::follows_for.
>
>
>
> if it's better to introduce the fava.scoped thing in a followup we can do that later; whatever is simpler

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. This changes the
account-only `with_account` door and relays passed with each call: one scope carries account,
cache, relays and relay set for every operation. The parenthesis changes the 2026-09-07 09:53
agreement that nested queries keep their own scopes; the later statement holds
([fava](fava.md) A31, A38).

> … outbox could keep a use_cache true, use_relay false for kinds:[10002] -> that way any new 10002 that comes in for whatever reason matches it and it updates its LRU

2026-09-10 11:26, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (routing): a
router uses scopes like an app does.

> how subscriptions work.
>
> A subs starts for filter kinds 1 use cache only and says to not hit any relay so whatever comes from other subscriptions should match it …

2026-09-11 09:27, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317` (`/explain` argument).
*Adjacent* (subscriptions): relay work off still observes.

> I had talked to you many times about the concept of using fava.scoped(…) as a way to set stuff like
>
> Cache use true/false
> Hit relays bool
> Which relays to read/write
> Exclusively get results from those relays or any
> Account to be used (in case relays are/might need AUTH, or for publishing
>
> I think the store should use this same scope, as well as fava-events, fava-publish

2026-09-11 14:10, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The five things a scope
carries.

> … No req_as. The use of the account is just in case a relay demands auth so we may auth with that account …

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Rejecting an agent's
planned `req_as(account, ..)`: on reads the account only answers AUTH; it does not partition
results. The user's 2026-09-18 10:14 "yes" to separate read connections per (relay URL, required account)
(below) was reversed on 2026-11-02 (below); no `req_as` method was asked for again, and the
account is named through the scope ([Authentication](authentication.md)).

> … 9. Yes
>
> 10 no. Also, ephemeral events should never be written to the cache. …

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Same message, answering
an agent's numbered list for the scope. Item 9 was "Events read over AUTH as Bob (for example a
Verse private group) are visible to Alice's scopes: **yes, visible**, since every account in one
Fava belongs to one local user"; the user agreed (A12). Item 10 was "`cache: false` affects reads
only, and every event is still written to the cache: **yes**. One relay REQ serves several scopes,
so \"don't store\" can't be per scope"; the user answered no. It was read as: a cache-off scope
writes nothing (A7), an interpretation replaced by the 2026-10-12 correction below.
The same message opens by rejecting keeping `Request::from` for a test (item 12). Items 11 and
13 to 16 got no answer in it; the agent asked them again at 16:56, and the user answered at 18:11
(below).

> … 2 yes, if a relay issues some authentication requirement because of a req the auth policy is enacted (with the account on the scope as the one the auth policy receives) …

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent*
(authentication).

> … 3 y
> 4 y
> 5 y
> 6 no
> 7 y …

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Same message, answering
the agent's 16:56 list, each item recommended "Yes":
- "3. Exclusive scopes also show your own events?": yes. Narrowed on 2026-09-30 (below) to events
  whose destinations include an exclusive relay, and narrowed again on 2026-10-23 (below) to events a
  relay in the scope has accepted or shown (A6).
- "4. With relays off, a publication is accepted locally and sent nowhere?": yes. Changed on
  2026-09-18 14:10 (below): such a publish is an error.
- "5. One relay set for both reading and writing?": yes. Changed on 2026-09-17 10:09 (below):
  `on_relays` names where to ask and publish, `exclusive_relays` separately limits what reads
  accept.
- "6. Replacements and deletions always reach the cache, even with cache off?": no. Together with
  the user's 15:42 "10 no", this was read as a cache-off write exclusion (A7); the 2026-10-12
  correction replaces that reading.
- "7. The two odd scope combinations get meanings, not errors?": yes. The agent's two
  combinations were exclusive relays with no relay set, and relays off with a relay set. Changed
  on 2026-09-17 15:25 (below): an invalid combination fails at `scoped()`.

> About:
>
> Reusing recent relay checks:
>
> KISS. No support for it at the primitive level. Only outbox router locally supports this in some in-memory state it tracks so it’s not constantly asking for 10002 of people. KISS. We might revisit this decision later but for now just build it in the outbox router. …

2026-09-12 09:19, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. This changes the
2026-09-07 recent-check scope field (`LastChecked`, memory budget): `Scope` has no recent-check
field. The outbox router's memory is in [fava-routing](routing.md). Its "no support for it at the
primitive level" is changed on 2026-10-28 ([Recent relay checks stay off the
scope](#recent-relay-checks-stay-off-the-scope)); `Scope` still has no such field.

> … 1. app registers a cache-only subscription (i.e. creates no subscriptions of its own on relays) for {kinds:[0]}
> 2. another part of the app registers a normal subscription for {kinds:[0],authors:[alice,bob]} …

2026-09-14 08:44, Pi session `01a09edb-a8d5-71b9-b0f9-9cc5c1604a5d`. *Adjacent* (events,
subscriptions): the worked case the user asked to see documented.

> so fava2 doesn't use the fava.scoped(...) things I've been talking about so much?

2026-09-14 09:15, Codex session `01a09f23-212b-74e1-b5d4-0fc4f08007e0`.

> so it still hasn't been applied????

2026-09-14 09:20, Codex session `01a09f23-212b-74e1-b5d4-0fc4f08007e0`. An agent said the scoped API
existed only in design documents and an unimplemented change.

> $openspec-propose

2026-09-14 20:01, Codex session `01a09f37-cf44-76f1-8504-9f8ecbf5a87b`. Having asked for "less verbose
approaches for this DSL" (19:55), the user asked for a proposal of the agent's recommendation:
fluent modifiers such as `fava.with_account(bob).only(hosts)` for common cases plus `scoped(Scope)` for
composition. Changed on 2026-09-17 07:59 (below).

> wht's this "View" thing you keep mentioning? does that exist? what is it?

2026-09-14 20:05, Codex session `01a09f37-cf44-76f1-8504-9f8ecbf5a87b`.

> and why "View"? it's such a generic name

2026-09-14 20:06, Codex session `01a09f37-cf44-76f1-8504-9f8ecbf5a87b`.

> FavaHnalde

2026-09-14 20:10, Codex session `01a09f37-cf44-76f1-8504-9f8ecbf5a87b`. An agent offered `View`,
`ScopedFava` or `FavaHandle` for the value that performs operations and carries a scope; the user
chose `FavaHandle`.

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

> but is there a cost in not making it optional and just having a Live\<Scope> that never actually changes? or a filter that never actually changes?
>
> like, what's the downside of making it omnipresent?

2026-09-15 09:47, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Idea, not settled; a live scope
was dropped on 2026-09-17 15:01 (below).

> explain in detail the shit the agent buried in those commas like "With no relay demand, it still builds the full apparatus: route computation, the network task, REQ bookkeeping, per-relay status tracking." --- all that shit sounds like terrible defects/coupling that need to be properly addressed

2026-09-15 10:13, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. *Adjacent* (subscriptions): relay
work off must cost no relay machinery.

> … FavaHandle should not have a "NetworkPolicy" that's complete fucking bullshit; the scope is "use relays for this or not", there is no made up "network policy".... ffs! man, life would be so much better if you fucking chose simpler solutions... I told a fucking agent that an app should be able to say "don't register any REQs on relays, just passively observe what comes in" and a fucking agent rube goldberg-machined it that simple thing into a "NetworkPolicy".... very "official sounding", very "serious".. …

2026-09-15 10:54, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> … fava-subscribe should literally just receive the damn favahandler, I dont know why you want to remove it.
>
> I dont know why you are referring to these tings as `via`, `only` and shit like that, aren't all these things just attributes of the FavaHandler struct? …

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> no, nothing special should be in FavaHandle methods! it should all just fucking call fava.subscribe() -- ideally FavaHandle::subscribe doesn't even exist and fava.scoped({ use_relays: false }) produces some thingy that carries that whatever is called next (ie.. fava.scoped.....{subscribe,publish,sign,...} executes with whatever options were choosen in the scoped() call.
>
> but if that's not possible because rust doesn't support something like that then favaHandle::subscribe() would need to just be a wrapper that ALL it does is call fava.subscribe(...., self) so that fava.subscribe receives the fava handle choices.
>
> but there CANNOT be ANY logic in FavaHandle::{subscribe,publish} that is NOT in fava.subscribe. i.e. fava.subscribe or .sign or .publish, etc is what carries the logic
> …
> and now you're asking about `only`... what the fuck, this is all shit that exists in fava.scoped({ only.... }) --- whatever fucking shorthands you invented to add to this shit is just syntax sugar on top but fava.only(['relay1']).account(bob) should be just equivalent to fava.scoped({ only: ['relay1'], account: bob })

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. The shorthands were dropped on
2026-09-17 07:59 (below), which also changes which side carries the logic: the handle, with
`fava.publish()` taking a default-valued handle. One path for both holds.

> ok, fix it then

2026-09-15 14:35, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. An agent reported that the
planned design for scoped operations still kept `NetworkPolicy`, `VisibilityPolicy` and fetch-stage machinery;
the user told it to fix that.

> ok, for now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc.... we might add the syntax sugar later
>
> Like the way I imagine this is that if I do fava.publish() (i.e. no .scoped()) then publish literally takes a FavaHandle with the default values, but .pbulish, sign, query, subscribe, etc, etc don't need to think about whether .scoped() or non-scoped() was used -- it's the same thing.

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. This changes the 2026-09-14
fluent-modifier proposal and the 2026-09-15 shorthand equivalence: no shorthands now. Adding sugar
later is an idea, not settled. It also changes the 2026-09-15 11:43 wording that `FavaHandle`
methods only wrap `fava.subscribe`: the handle carries the logic and `Fava`'s methods use a
default-valued handle.

Superseded for identity on 2026-11-02 (quoted under "Who acts, and how relays are used" below):
identity has its own door; the ruling still holds for relays.

> let's remove the stuff that scoped() provides from fava for now. So instead of calling
> fava.publish() or fava.query(), etc etc apps will always call fava.scoped(....).publish(). And we
> can have a fava.default() which returns the currently configured scope so apps can do
> fava.default().publish(...) -- this is just to simplify things for now; once things work ok we
> will add back some convenience methods.

2026-10-10, current conversation. This changes the direct-default-operation design above. The
settled rule is scoped/default-handle-only operations. `fava.default()` is the configured-default
factory. Only signatures beyond that direction and later convenience methods remain open.

> can we have fava.subscribe() which equals fava.default().subscribe() and same for .publish() ?

2026-11-02, current conversation. `Fava::subscribe` and `Fava::publish` forward to
`fava.default()` ([fava](fava.md) A8); the handle still carries the logic.

> regarding "policy" I don't want this to grow into some complex stupid shit, I want it to be simple; that doesn't mean it can't be typed, but it should invent a new type; we already have a type for relays

2026-09-17 08:03, Codex session `01a0ae58-7d0a-7281-86ac-7a843a157888`. "it should invent a new type"
reads, from the sentence around it, as "should not"; the design adds no relay type (A1).

> perhaps the interesting approach is to treat "FavaHandle" as "current configuration", and maybe the app can change it easily like
>
> fava.default.use_relays = false
>
> which makes
>
> fava.subscribe() have the use relays = false
>
> and fava.scoped({ use_relays: true }).subscribe() uses relays?
>
> Scope::account shouldn't be `Current`, I don't know what that `Current` class is but it's wrong, it should be a signer or a session

2026-09-17 08:07, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The origin of changeable
defaults. The `Current` account marker is not on master. Superseded for relays on 2026-11-02: "there should be no "app-wide" relay
defaults; that's the job of routers" (A28).

> let's focus on minimal changes, don't change anything just because I use the wrong name like "Signer" or "Account" -- stay focused on the minimal possible change we can ship related to this scoped() thing -- I want to land things, not eternally expand the scope of things

2026-09-17 08:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. An agent asked whether a new
`Session` should govern signing and relay AUTH; the user asked for the minimal change instead. The
scoped account stays an account key (A1). This changes the 08:07 "it should be a signer or a
session". Superseded on 2026-11-02 by "Session, yeah, sue" (A28).

> wouldn't it be easier to make the mutable default something like fava.scoped({ .... }).apply() such that the mutex change happens within apply() and it can be owned in some way by it? I don't know, maybe what I'm saying its totally stupid -- don't just agree with me reflexively, guide me

2026-09-17 08:58, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> so something like fava.apply(fava.scoped({ .... })) ?

2026-09-17 09:20, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. An agent had recommended
`fava.apply(overrides)` to change future defaults and `fava.scoped(overrides)` for an independent
handle, same override type.

> ok, great -- should we make this a new openspec proposal or update the existing one? I want to execute this asap

2026-09-17 09:22, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The agent recommended
`fava.apply(overrides)` over passing a handle to `apply`; the user agreed. Superseded for relays on
2026-11-02: "there should be no "app-wide" relay defaults" (A28).

> no backwards compat, right? no bullshit? $simplify $cohesive $karpathy-guidelines

2026-09-17 09:35, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. About the change that
introduced scoped defaults: the removed per-call selectors got no compatibility aliases.

> "Explicit live relays: preserves behavior currently used across dozens of selector call sites." this sounds bad -- wdym? $explain

2026-09-17 09:44, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> relays should just be relay urls always, not relays $openspec-update-change

2026-09-17 09:45, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. An agent recommended
dropping explicit relay selection from `Scope`; the user kept it, as plain URLs.

> ok.... then the current proposal is wrong....

2026-09-17 09:55, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The agent had said the new
proposal's `Scope` had only account, `use_relays` and relays, and dropped the older "admitted
sources" (reading only from some relays).

> ok, what I want is more like this:
>
> fava.scoped({ account: bob, sources: { [exclusive_]relays: [ relay1, relay2 ], cache: bool, routing: bool })
>
> I think that covers them all?
>
> sources.exclusive_relays = from what relays to accept events from or to publish to
> sources.relays = from what relays to add a demand/publish to
> sources.cache = query the cache?
> sources.routing = use the router to add relays? (equivalent to what we've called in the past "auto" routing vs "explicit" routing)
>
> when setting relays or exclusive_relays routing defaults to false
>
> for example:
>
> fava.scoped({ account: bob, sources: { relays: [relay1] } }.publish(...) -> publish as bob in relay1
> fava.scoped({ account: bob, sources: { relays: [relay1], routing: true } }.publish(...) -> publish as bob in relay1 and in whatever else the routers say to publish to
> fava.scoped({ account: bob }.publish(...) -> publish as bob in whatever the router say to publish to
>
> fava.scoped({ account: bob, sources: { exclusive_relays: [relay1, relay2], relays: [ relay1 ] } }.subscribe(....) -> receive events (authing as bob if one of the relay requires auth) from either relay1 or relay2, but only create a REQ demand on relay1 (but, i.e. if there are events in the cache that match coming from relay2 send them over
>
> fava.scoped({ sources: { exclusive_relays: [relay1, relay2], relays: false, cache: false } }.subscribe(....) -> receive events without creating any REQ demands on any relay, without loading anything from the cache, exclusively from events coming from relay1 or relay2 (i.e. since this doesnt use the cache nor generate REQ demands, the only way events would come into this subscription is when another subscription is active and new events we didnt have before in the cache are sent by the relay)
>
>
> thoughts on something like this?

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The shape of `Scope` today.
The relay array was renamed at 10:27 (below). "or to publish to" in the `exclusive_relays` line is
what master does (A6). At 10:36 he confirmed the agent's restatement that for publication only
these destinations are allowed. The separate relay sets change the user's 2026-09-11 18:11 "5 y" to one
relay set for reading and writing.

> ok
>
> also: exclusive_relays on its own is valid: i.e. scoped({ exclusive_relays:[relay1], relays:[relay1] }) is equivalent to scoped({ exclusive_relays:[relay1]})  --- i.e. the user doesn't need to specify both "only from these relays" and also "demand a req on this relay", they would only use both for the very very rare case where they are different.
>
> to avoid the relays bool vs array let's just name the array of relays "on_relays" or something like that

2026-09-17 10:27, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The "ok" answers an
agent's explanation that `cache: false` skips historical store reads, at opening and when filters
change, and still observes newly accepted events (A7). This renames the 10:09 `sources.relays`
array to `on_relays`; `relays` stays the yes/no switch.

> $openspec-update-change

2026-09-17 10:31, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The agent said `on_relays`
reads well, explained `relays: false` / `on_relays` / `exclusive_relays`, and recommended that
`on_relays` be a subset of `exclusive_relays` when both are present; the user told it to update the
change. The subset rule was withdrawn at 10:38 (below).

> oh so you are just asking for more confirmation and that's it but your proposal doesn't deviate at all from what I told you I wanted....?

2026-09-17 10:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The agent answered that the
subset rule was the one thing the user had not asked for and dropped it; both relay sets stay
independent, as the user's 10:27 "very very rare case where they are different" needs.

### Live relays, then none

> can't the scope have a live list of relays instead?

2026-09-17 11:21, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. An agent's review had found that
plain relay URLs in `Scope` break the group crate's live host-relay reads. Idea, not settled;
changed at 15:01 (below).

> What if, what if the entire Fava handle itself is live? Like, for example, when there's a change, couldn't it reconcile what has changed? I have no idea. Maybe it's a stupid idea.

2026-09-17 11:40, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Idea, not settled.

> Simple groups crate would have to listen for changes on the list, on the on the handler or whatever. Couldn't just fava handle do that, and that's it?

2026-09-17 11:41, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Idea, not settled.

> … NO!
>
> No exceptions; this is simpler, stop trying to be so fucking clever! if a thing is still running, it reacts to changes in the live relays, if its not live, it doesnt; stop trying to be so clever and adding exceptions to things

2026-09-17 14:44, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, rejecting an agent's rule that
finite calls sample a live relay set while subscriptions follow it. Changed at 15:01.

> ok, this is not fucking worth it; let's remove capability of live changing relays and simple groups should just not support that either

2026-09-17 15:01, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. At 14:49 the agent had
rewritten a separate live-relay proposal to the user's "no exceptions" rule; its last message before this
one asked about a different item (04, below). This changes the 11:21–14:44 live-relay ideas:
relay sets in a scope are fixed values.

> I want the simple version; whatever is the simplest, no live relays can be specified, do you fucking understand?

2026-09-17 15:06, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

### Validation and normalization

> for item 02, any mix of exclusive relays and demand for routing should simply faily at the scoped() call level -- any invalid combination should immediately fail:
>
> fava.scoped({ exclusive_relays: ...., use_router (or whatever is called): true }) // fails loudly or throws or whatever
>
> btw, I see your code sample has an WriteRelays -- if that symbol actually exists then we need to add another tracking item like the others and ensure that shit gets removed; there's no fucking reason for a fuckign symbol for "WriteRelays" vs "Readrelays" or something like that...

2026-09-17 15:25, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Item 02 was how a publication
stores explicit relays plus routed relays limited by `exclusive_relays`. This changes the user's
2026-09-11 18:11 "7 y" that odd combinations get meanings rather than errors.

> 04 = who cares, just normalize, the "history" is completely irrelevant -- KISS!

2026-09-17 15:30, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Item 04: applying
`exclusive_relays` also writes `on_relays` and routing false, and clearing it later does not undo
them. At 14:54 an agent had recommended deleting that cross-field inference so that clearing
`exclusive_relays` reverses it completely; the user kept normalization instead.

> yes

2026-09-18 10:14, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. *Adjacent* (authentication): an
agent asked whether reads keep separate connections per (relay URL, required account); the user
agreed. The user reversed it on 2026-11-02:

> I think this is wrong; I think it should be unattributed until someone logs in on that connection

2026-11-02 09:17, Claude Code session `58f13296-a5d0-471a-b537-0b93a8c45981`. *Adjacent*
(authentication): one connection per relay URL, unattributed until it authenticates; work as an account uses that
account's connection if one exists, otherwise the unattributed one. His full words are in
[Authentication](authentication.md).

> publish with relays=false or empty on_relays and routing false should immediately error out for publication -- i.e. there's no point in saying .publish() when we have guarantee that the publication will never be sent anywhere -- there is "local-only" publication

2026-09-18 14:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. An agent reported that both
`relays = false` and `relays = true` with empty `on_relays` and routing off were already shipped as
a local-only publication, recommended keeping that, and asked "keep or reject?"; the user made
both an error. This changes that earlier design, and the user's own 2026-09-11 18:11 "4 y" that a
publication with relays off is accepted locally and sent nowhere. The last clause is read as "there is no
local-only publication" (A10). *Adjacent* (publications).

> I don't know what's the right call this is an implementation detail and I dont know what any of this means -- what you do reocmmend?

2026-09-24 09:13, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. An agent asked the user to
choose whether `Fava` is one non-cloneable owner with separate views or stays cloneable next to
`FavaHandle`; the user left it to the agent (A11).

> ok

2026-09-24 17:44, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent reported that
the non-cloneable-owner shape was an agent's design, not the user's, and recommended keeping master's
shape (`Fava` cloneable); the user agreed ([fava](fava.md)).

> local events should only qualify if they want to publish in that relay when exclusive_relays is set -- send a subagent to $openspec-propose it

2026-09-30 13:38, Codex session `01a0f256-4726-7020-b8c7-d2b56c07d1e2`. Narrows the 2026-09-11
agreement that exclusive scopes show local events: destination intent must match the exclusive relay set.
Planning requested; implementation has not been authorized in this request. Overturned by the
2026-10-23 answer below.

> ok, fuck it, let's go with option i: show the post once the relay sees it; it'll only affect queries that ask for a specific relay so that's fine

2026-10-23 20:14, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`. Answers the agent's question
whether an exclusive-scoped observation shows the app's own unpublished event by its intended relay
(option i: only once a relay in the scope has accepted it or shown it on a REQ). This overturns the
2026-09-30 "local events should only qualify if they want to publish in that relay". The
2026-11-09 approval below restores admission by current intended destination through a separate
temporary cache association (A6).

> > Let Scope compute publication relay selection
>
> Yes, good catch; exceptions/leakage or almost always signs that something wasn't properly done.
>
> That said, the example for on_relays/exclusive_relays for the publication flow doesn't make sense: if I do something like `fava.scope( on_relays = { A, B }, exclusive_relays = { B, C }).publish(event)` we should just ignore on_relays and publish to what's on exclusive_relays. Meaning, if the publish has on_relays and no exclusive_relays, we publish to  on_relays and to wherever the routers say. If we have exclusive_relays we dont ask for any routes from the routers and exclusively publish to wherever exclusive_relays says, regardless of what on_relays says.
>
> makes sense? lets make sure this is $cohesive -- if I'm getting something wrong let me know, don't just blindly comply.

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
For publication this replaces the intersection design: exclusive destinations override
`on_relays` and routers. Without an exclusive set, explicit destinations supplement incremental
router destinations. The message does not change read admission or read relay demand.

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
This replaces the prior routing parameter, default-off normalization, and exclusive/routing
rejection. Reads request the exclusive set and admit the union of both sets when both are
present; publications use only the exclusive set. Otherwise explicit relays add to incremental
router destinations. The `relays` switch still controls whether work asks the network. The
read-admission union was dropped on 2026-10-28 ([below](#exclusive-set-clears-on-relays-scope-getters)).

> the event verification when cache is false.... jesus christ, that's such a mundane detail, but sure, yes, it can check the cache to see if the event was already validated, but ffs, this is such an irrelevant detail...

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-events](events.md) and
[fava-event-store](event-store.md) carry the same message). `cache: false` does not stop shared
verification from consulting the store to see whether an event was already validated.

> that's wrong, publications cache:off means nothing, cache:off just means "don't read from the cache" -- if an event is correctly published to a relay, even with cache:off in the scope, the event should be added to the cache.
>
> in that example both an observer and the cache should have version 3 (once the event is published to a relay).

2026-10-12, current conversation. This replaces the old interpretation that cache-off suppresses
writes: `cache` controls reads only. A successful relay publication is cached with its full event,
even when its scope has cache off.

> whether a relay eose's before the cache serves the event it had it doesn't matter, an event comes in from some source, most likely the cache since it would be way faster, if the relay sends a different event with a higher created_at on the same coordinate then a replaced event is issued to the observer. This is pretty obvious; there is no "composed read finish" -- events are just streamed into the observer as they arrive.

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-subscriptions](subscriptions.md)
carries the same message). Confirms A7's "matches accepted after the call opens still arrive":
nothing gates a relay's EOSE on matching, cache or app consumption finishing first, so events and
ordinary coordinate replacements keep streaming from whichever source, cache or relay, delivers
first.

### Unsourced

None. The scope rule agents' working notes recorded as the user's comes from the user's 2026-09-11
15:42 answer to item 9 (visibility across accounts). The notes' item-10 reading, that `cache: false`
also stops writes, is replaced by the 2026-10-12 correction quoted above.

### Event-flow decisions

> … weather reads may bypass reading from the event store -> we can remove that, but we must have a way of saying that querying the relay for live data must be done, for example an app might say "give me alice's **current** kind:0" which must query the relay regardless of whether we already have alice's kind:0 in the cache …

2026-10-17 10:53 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Removes
the cache-read choice. Relay work remains independently requestable even when stored matches exist.
Superseded for reads on 2026-11-02: "use_cache(false) means it bypasses the cache … I guess we could
call it skip_cache() instead" (A28).

### Signing uses the scope's account only

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-27, current conversation; exact session and UTC time unavailable. *Adjacent* (accounts): the
agent's plan, which the user directed be implemented, makes the scope's account the only source of
the signing account: no account in scope fails signing with `NoAccount`, and the event's author and
the current account never substitute. This changes, for signing, the 2026-08-17 21:24 and 2026-09-03 06:11
"without a choice the current account is used" and the former A12 rule that signing takes the
event's own `pubkey`. The 2026-10-28 ruling below changes it again: the scope carries the signer
itself.

### Scopes carry the signer

> scopes are told "use this signer", so there's no "lookup" and "waits if that signer is missing or unavailable" only makes sense for when a signer is a remote signer that can't sign, but the remote signer CAN receive a .sign() order, but it can't fulfill it until the remote signer comes online, but that's something the remote signer should own anyway

> fava can be told "use this signer by default"

2026-10-28, current conversation; exact session and UTC time unavailable. The full set of words is in
[fava-signer](signer.md#signers-belong-to-scopes). This replaces the scope's account key with the
signer (A1, A12, A26): `Scope::with_signer`, no lookup, and `Fava::apply` with a signer is the
default signer ([fava](fava.md) A6).

### Exclusive set clears on-relays; scope getters

Asked whether "only this relay" should keep needing `on_relays([]).exclusive_relays([relay])`:

> yes, exclusive_relays should clear on_relays, the "only ask relays A, B, C but also accept events from relays A, B, C, D" is YAGNI, we can drop that support

Asked about `Scope` having no getters, so the e2e REPL kept its own copy of what `/scope new` was
given:

> add getters, clean the repl

Asked whether "start from fava's built-in defaults, not the app's" should be a constructor instead of
clearing field by field:

> ok, Scope::root() is good

Asked whether `Scope`'s getters (`get_account()`) and builder setters (`account(..)`) should follow
Rust naming:

> yes, switch interfaces to whatever is rust-idiomatic

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`. The first changes the
2026-10-07 mixing rule for reads ("if something comes attributed to one of the relays in on_relays
… accept it"): reads under an exclusive set admit only that set (A22). The second replaces A21's
"`Scope` is write-only" (A23). The third adds A24 and the fourth A25. [e2e apps](e2e-apps.md) is constrained by both.

### Recent relay checks stay off the scope

> … fava.subscribe({ kinds:[0], authors:[alice,bob,carol] }, { accepted_staleness: 3600 })
> …
> I dont think this should go on a scope tbh

2026-10-28 13:38, Claude Code session `e04fdd86-f6a6-4458-91a2-52ebb55e603a`. *Adjacent*
([fava-subscriptions](subscriptions.md#reusing-recent-relay-checks), where the whole message is
quoted). Accepting a recent relay check is a per-call option on `subscribe`, not a `Scope` field
(fava-subscriptions A41).

### Read-only scopes

> I want to add read-only support so I can do something like use a scope from the point of view of some npub

2026-11-02 08:37, Claude Code session `58f13296-a5d0-471a-b537-0b93a8c45981`. It answers the
2026-07-23 wish for "read only sessions" ([wanted capabilities](../notes/wanted-capabilities.md)).
A scope can name an account without a signer (A27).

### Who acts, and how relays are used

> I have the feeling we've mixed on scope two separate things "who are we acting as (alice or bob)" and "how to interact with relays/cache" -- is that right?

> give me a proposed DSL

2026-11-02, Claude Code session; exact id and UTC time unavailable. Between the two, an agent
answered yes and listed his scope rulings.

> I am pushing back on the "only scoped()" for identity and all that, so don't keep resurfacing it...

2026-11-02, same session, after an agent's DSL kept the account inside the scope on the strength of
the 2026-09-17 ".scoped() to be the only way" ruling. This reverses that ruling for identity.

> wht if we get rid of scoped() stuff and move the relay/cache settings stuff to be chained like
>
> fava.subscribe(...).use_cache(false).on_relays([relay1,relay2]).start()
>
> fava.publish(...).only_on_relays([relay1])

> I really dislike "accounts"

> yes, fava::new should stop taking signers

> about fava-follows: follows shouldn't have its own relay settings

> use_cache(false) means it bypasses the cache, as-in, it doesn't read from the cache at all. I guess we could call it skip_cache() instead.

> huh? I dont undetstand; there should be no "app-wide" relay defaults; that's the job of routers, particularly of app router that always returns the configured relays as the router to be used

> Session, yeah, sue.

2026-11-02, same session, in that order: a direction floated as a question, then three answers to
an agent's questions (the identity door's name, `Fava::new`'s signers, and whether `follows`
takes relay settings), then answers to the next three (what `use_cache(false)` meant, app-wide
relay defaults, `Session`). Proposed answer: A28.

> do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes so basically I would log in, a subscription starts and remains open pulling the kind:3 of that pubkey and mapping it to the p tags basically so sub2 is a kinds:[1] and authors has all the pubkeys tagged in the kind:3 retrieved

> this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!

2026-11-03, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is unavailable. The first message asks for a
subscription whose filter field is another subscription's mapped, live result; the second puts the
mechanism at the primitive level, with `fava-follows` as a DSL over it. *Adjacent*: the scope reaches the nested queries ([fava](fava.md) A31, A38).

### Simple-group operations use the ordinary builders

> group.publish(&fava, event_builder).start() -> instead of an .simple_group(...) in the event builder. It sets the h tag (if it wasnt set), and calls with the appropriate relays function so it publishes to the correct relays
>
> no need to change fava.* with simple groups functions
>
> Q3. B, for now; we'll need to revisit this.

2026-11-09, Claude Code session `2d8c4ab5-3119-4060-b120-6b5022b24451`, transcript location
517; exact UTC message time unavailable. The crate prepares the draft and chains the existing
exclusive-relay builder setting. Q3 confirms exclusive-relay admission for simple-group reads:
own events appeared after a group relay accepted or returned them. The later 2026-11-09
optimistic-read approval supersedes that restriction (A6).

> Preserve each relay’s version

> let's agree on what the right design for that fix is; don't yolo/hack it

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The first answers the same-author/kind/d example, t1 only on A and newer t2 only
on B: A-only reads must keep A's version. Ordinary unscoped reads stay globally current. The
generic design and the result for an exclusive set containing several relays need agreement
before implementation ([Protocols](protocols.md) A17).

> lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message time
unavailable. Temporarily defers the preceding per-relay metadata requirement. The reviewed
generic proposal is preserved in
[Deferred relay-specific current versions](../notes/relay-specific-current-versions.md).
Exclusive-relay source admission and global coordinate replacement remain unchanged. The
temporary metadata-view winner was then clarified below, since last relay arrival is distinct
from Nostr event-date ranking ([Protocols](protocols.md) A17).

> latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

> not the coordinate itself... the filter...

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The immediate correction changes "coordinate" to "filter". The temporary metadata
rule uses latest `created_at` through ordinary filtered queries and generic selection/order.
Relay source admission and global coordinate replacement remain unchanged; the generic
per-relay-current proposal stays deferred ([Protocols](protocols.md) A17).

### Optimistic reads restricted to relays

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
unavailable. Approves current intended-relay associations for optimistic reads using the same
cache query and live admission; the full request is in
[fava-event-store](event-store.md#optimistic-reads-restricted-to-relays). Supersedes the
2026-10-23 confirmation-only exclusive-read decision. Relay selection and router participation
are unchanged.

## Assumptions

The 2026-11-09 simple-group ruling replaces the protocol-helper mechanism in A15; see the
Requested addition and [Protocols](protocols.md) A13–A17.

A1 to A27 describe the partial `Scope`, the `Scoped` handles and the app-wide defaults that A28
replaced; they are history, and where one disagrees with A28 or the [Design](#design), A28 holds.
`ResolvedScope` in them is today's plain `Scope`, and `Scope::new()`, `root()`, `Setting`, `apply`,
`scoped`, `default` and `defaults` no longer exist.

- A28. **No handles: settings are chained on the operation; who acts is a session (built, steps 8
  to 10, 2026-11-02).** This replaces the two earlier revisions of this assumption
  (one `Scope` with handles following the defaults; then `with_account` on handles).

  *The shape.* Every operation is a builder, and its settings are chained on it:

  ```rust
  let sub = fava.subscribe(&filter).on_relays([relay1, relay2]).start(); // dropping it closes it
  fava.publish(event).only_on_relays([relay1]).start()?;
  let events = fava.query(&filter).only_on_relays([relay1]).get();
  let signed = fava.sign(draft).await?;  // as the logged-in session
  ```

  - **Relay setters**, on `subscribe` and `publish`:
    - `.on_relays(..)`: today's `on_relays`, additive to routers;
    - `.only_on_relays(..)`: today's `exclusive_relays`, no routers. When it is set, `on_relays`
      is ignored, whatever the order of the calls;
    - `.use_relays(false)`: no relay work.
    `query` reads only admission (fava lib.rs:174–177), so it gets only `.only_on_relays(..)`.
  - **Who acts**: `.with_session(s)`, on `subscribe` and `publish` only. Without it, the
    operation runs as the session logged in when it starts.
  - `fava.sign(draft)` stays a plain future, as the logged-in session. Signing as another
    signer is `signer.sign(draft)`, which the app already holds (fava-signer lib.rs:57), so a
    `with_session` there would be a second door.
  - `subscribe` keeps `.start()`. `publish` gains a terminal `.start()`, since a Rust builder
    needs one; his sample left it out. `query` ends in `.get()`.
  - `fava.publication(id)` and `fava.stop_publication(id)` take no settings and move to `Fava`.

  *What goes, and who resolves.*
  - **Deleted:** `Scoped`, `Fava::scoped`, `Fava::default`, `Fava::apply` and `Fava::defaults`;
    `Scope` the partial builder, with `Setting`, `apply`, `root` and the A21–A25 getters and
    setters; and the previous revision's handle-replay fix, since there are no handles to freeze
    inherited settings.
  - **`fava-scope`** keeps one plain value: today's `ResolvedScope`, renamed `Scope`, holding
    `session`, `use_relays`, `on_relays` and `exclusive_relays`. Apps never build it.
    `fava-subscriptions` and `fava-publications` keep receiving it, unchanged.
  - **Resolution is owned by each builder's terminal** in `fava`: `start()`, `get()`, or the
    `sign` future. The terminal fills the plain `Scope` from the chained setters and the session
    logged in at that moment. That is when the operation starts, which keeps what held before:
    - AUTH is answered with the session the operation started with;
    - a publish racing a log-in signs nothing as the wrong key (`sign` replaces the author, and an
      unsigned event with the old author fails with `SignerMismatch`);
    - a held subscription keeps its starting session.
  - **No app-wide relay defaults.** The user: "there should be no "app-wide" relay defaults;
    that's the job of routers, particularly of app router that always returns the configured
    relays". `Fava::apply` goes. App-configured relays come from `AppRouter`, the app router
    [fava-routing](routing.md) A11 already designs, installed with the others.
    - *Whole-app offline* is not a fava setting, per that answer, and none is added. A lost
      network is handled where it is today: relays reconnect and rewrite their subscriptions and
      waiting sends (fava-relay A4–A5), and publications wait (fava-publications A12). One
      operation can still say `.use_relays(false)`.

  *Sessions, not accounts.* The user: "I really dislike "accounts"", and on 2026-09-07 "Keys are
  NOT accounts … `fava.sessions.login(Fava::Signer::PrivateKey.new('nsec1.....'))` or
  `fava.sessions.login(Fava::Signer.ReadOnly.new('npub1....'))`" and "`fava.withSession('<alice>')`
  … a very nice DSL" ("converging too"). Settled 2026-11-02 ("Session, yeah, sue"):

  ```rust
  pub enum Session { Signer(Arc<dyn Signer>), ReadOnly(PublicKey) } // fava-scope's
  // From<PublicKey>, From<Arc<S: Signer>>, From<Arc<dyn Signer>> (no overlap, per the last review)
  impl Fava {
      pub fn log_in(&self, session: impl Into<Session>);
      pub fn log_out(&self);
      pub fn current_pubkey(&self) -> Live<Option<PublicKey>>; // his "$currentPubkey"
  }
  // on every operation builder:
  pub fn with_session(self, session: impl Into<Session>) -> Self;
  ```

  - `current_pubkey()` returns a key, not a session, which is what a filter needs. The name is his
    own: `$currentPubkey`, and `fava.session().currentPubkey()` on 2026-09-15.
  - The word also names `fava-relay`'s `TransportSession`, a private `Session` in
    `fava-transport-websocket` and the REPL's `pub(crate) struct Session`
    (examples/fava-repl/src/module.rs:94). None clashes in Rust; the REPL's is renamed when
    `fava::Session` is bound there.
  - Every account-named app API is renamed: `ResolvedScope::account()` becomes
    `Scope::session()`, and `PublicationRecord.account` (fava-publications lib.rs:105, which apps
    reach through `fava.publication(id)`) becomes `session` or `author`. `SignError` and
    `PublishError` keep their variants.

  *Signers reach delivery through sessions, not `Fava::new`.* The user: "yes, fava::new should stop
  taking signers".
  - `Fava::new(publication_store, event_cache, transport)` has no `signers`.
  - Only `log_in(Session::Signer(s))` hands `s` to fava-publications for restored work. It binds
    `s` to every unsigned, unfinished publication by `s.public_key()` that has no per-publication
    signer and no `Signer(..)` refusal, then resumes each one. `resume` is private today
    (fava-publications lib.rs:667) and returns early when a task is running (lib.rs:681), so the
    call is safe to repeat and covers tasks that have not yet recorded `SignerUnavailable`. A
    failed signing ends the delivery task (lib.rs:765), so resuming is required.
  - `with_session(signer)` on one publish binds that signer to that publication only, through
    today's per-publication map (lib.rs:508–512). Binding it to other publications by the same
    author would make the signer a registry chosen by author, which the user ruled out on
    2026-10-28 ("there's no "lookup"").
  - `log_out` takes back nothing: a publication already bound keeps its signer and finishes.
    That matches today, where a publication keeps the signer of the scope it was published under.

  *As built (build step 8, 2026-11-02).* The sessions, `log_in`/`log_out`/`current_pubkey`, the
  `Fava::new` change and the bind-and-resume above are built; `with_session` per publish was the
  old `Scope::with_session` until step 10.
  - `Session` is public in `fava-scope` with `public_key()` and `signer()`. `ResolvedScope::session()`
    returns `Option<&Session>` and `Scope::session()` returns `Setting<&Session>`, not keys;
    `Scoped::account()` became `Scoped::session()` returning `Option<Session>`. The rename on the
    record is `PublicationRecord.session`.
  - The logged-in session is a `Value<Option<Session>>` in `fava`, and `current_pubkey` a separate
    `Value<Option<PublicKey>>` set only when the key changes. `default()` and `scoped(..)` add the
    logged-in session to the relay defaults, then the scope's own. `Fava::apply` ignores a session
    in its `Scope` (it applies the rest, then clears the session from the defaults), so `log_in` is
    the one door; `defaults()` carries relay settings only.
  - `FavaPublications::bind_signer(signer)` is the new public door; `start_delivery` and the
    `Delivery` assembly lost their `signers`. A delivery task that has looked up its signer and
    found none, but not yet recorded `SignerUnavailable`, can still miss a bind that lands in
    between; the next `log_in` covers it. The spec's "covers tasks that have not yet recorded
    `SignerUnavailable`" holds for tasks before the lookup.
  - The REPL: `Scope.with_session` takes a signer or a key (`convert::session`), `clear_session`
    and `session()` replace the account methods, and `Fava` gains `log_in`, `log_out` and
    `current_pubkey` (a snapshot there). The REPL's `account` module keeps its name.

  *As built (build step 9, 2026-11-02).* `Fava::publish` and `Scoped::publish` return
  `fava::PublishBuilder`; its `.start()` returns `Result<PublicationId, PublishError>` as the
  direct call did. `FavaPublications::publish(event, scope)` is the owner crate's call and is
  unchanged. The REPL has a `PublishBuilder` type with `.start()`; its scripts and READMEs call it.

  *As built (build step 10, 2026-11-02).* Everything above under "What goes" is deleted, and the
  setters are chained as written; the user's words are the three quoted in this assumption.
  - `fava-scope` keeps `Session` and one plain `Scope` (today's `ResolvedScope`, renamed) with
    `Default` and the `with_session`, `with_use_relays`, `with_on_relays` and
    `with_exclusive_relays` methods for the owner crates and their tests. `fava` no longer
    re-exports `Scope`. `Setting`, `Scope::new`, `root`, `apply`, `clear_*` and the getters of the
    partial scope are gone.
  - `fava` has `SubscribeBuilder`, `PublishBuilder` and the new `QueryBuilder` (`Fava::query`,
    `.only_on_relays(..)`, `.get()`). The first two carry `on_relays`, `only_on_relays`,
    `use_relays` and `with_session`; each replaces its earlier call, and `only_on_relays` wins over
    `on_relays` whatever the order. They hold the owners they call and the logged-in session
    `Value`, not a `Fava`, so a held builder (`Feed`'s) does not keep the routing and relay owners
    alive. `start()` and `get()` resolve the scope.
  - `Fava::sign(draft)`, `publication(id)` and `stop_publication(id)` are on `Fava`. `sign` reads
    the logged-in signer when it is called and finalizes the draft when the future is first
    polled. `Scoped::session()` and `Scoped::signer()` have no replacement: an app that logged a
    signer in holds it, and `current_pubkey()` is the key.
  - `follows(&Fava, authors)`; fava-router-outbox keeps no handle (`.use_relays(false)` on its
    held reads, `.only_on_relays([indexer])` on its indexer reads); `fava-feed` pins a page with
    `.only_on_relays([relay])` on the cloned builder.
  - The REPL: `Fava` has `query`, `subscribe`, `publish`, `sign`, `publication` and
    `stop_publication`; `SubscribeBuilder` and `PublishBuilder` have the four setters,
    `QueryBuilder` has `only_on_relays` and `get`; `Scope`, `Scoped`, `apply`, `scoped` and
    `default` are gone. `LocalSigner` gains `sign`, the way an app signs as a signer that is not
    logged in. `fava-repl --relay <url>` (repeatable) configured the `AppRouter` router it installed
    at startup, ahead of the empty outbox and fallback (replaced on 2026-11-03 by flags and then by a script that
    installs its own routers, [routing](routing.md) A33). The
    e2e launcher gives relay addresses to the REPL only as `--var` names a script reads (e2e A98),
    so the e2e scripts chain `.only_on_relays([$relay])`. `subscriptions::query(..)` adds its relay
    to the session's fallback router so its `follows` read reaches it.

  *`follows` reads with the defaults.* The user: "follows shouldn't have its own relay settings".
  It becomes `follows(&fava, authors)`. Its kind-3 read is `fava.subscribe(..).start()` with no
  setters, so routing decides; with the outbox router installed, that reaches the authors' write
  relays (Protocols A29). The only owner-crate public function taking `&Scoped` on master is
  `follows` (searched `pub fn ..(&Scoped` in `crates`; fava-follows lib.rs:17, README:11).

  *Routers.* `fava-router-outbox` uses `fava.scoped(Scope::root().with_use_relays(false))` and
  `.scoped(Scope::root().with_exclusive_relays([relay]))` (lib.rs:44, 270). These become
  `fava.subscribe(..).use_relays(false)` and `.only_on_relays([relay])`. `Scope::root()` existed
  to ignore app defaults; with no app defaults there is nothing to ignore. Its reads run as the
  logged-in session; nothing reads it on reads today.

  *`Feed::new` composes.* It already takes `SubscribeBuilder`s (fava-feed lib.rs:83), so chained
  settings ride on them: `Feed::new([fava.subscribe(&f).only_on_relays([r])])`. Its page pinning,
  `SubscribeBuilder::scoped(pinned)` at lib.rs:741, becomes `.only_on_relays([relay])` on the
  cloned builder. A page started after a `log_in` runs as the new session, not the head's; this
  matters only once AUTH is built (fava-relay wire.rs:145, 166).

  *What an app loses.* "Everything this component does goes to relay X" was a held `Scoped`
  passed to the component. On master that pattern exists only as `follows(&Scoped, ..)`, which the
  user has now ruled out, and in REPL variables. The REPL's `$scope` bindings are test-app
  plumbing, not a fava caller. A component keeps its relay list and chains it, or keeps a
  `SubscribeBuilder` template and calls `with_filters` (fava A27, already built). No new door is
  proposed.

  *`skip_cache()`.* The user: "use_cache(false) means it bypasses the cache, as-in, it doesn't
  read from the cache at all. I guess we could call it skip_cache() instead". This supersedes A20
  for reads.
  - **Where it goes.** `.skip_cache()` goes on `subscribe` only. A `query` reads only stored
    events, so it would always return nothing; it gets no such setter.
  - **What it reads.** A skip-cache subscription reads nothing stored, neither at start nor when
    its filter changes. It skips `fava-observations`' backfill, which reads the cache and
    unfinished fava-publications through `events.query`. On a filter change it drops what no
    longer matches and adds nothing from storage.
  - **What it receives.** It starts empty and gets every matching event that reaches fava-events
    after it starts: from its own relays, from other subscriptions' relays, or from a local
    publish. That includes an event the cache already held, when a relay sends it again:
    fava-events writes and emits every valid arrival, repeats included (lib.rs:338–339), and the
    observation adds an event it does not hold (fava-observations selection.rs:150–160).
  - **It always asks its relays itself.** A REQ that joins an equal open one sees only frames
    after it joined (relays A46), and a recent relay check can skip a relay
    (fava-subscriptions lib.rs:543–560). Either would leave a skip-cache subscription without its
    relays' history. With relay work on, `skip_cache()` therefore also sets `groupable(false)`
    (relays A47) and ignores `accepted_staleness`. So
    `fava.subscribe(&f).skip_cache().on_relays([r1, r2])` shows what r1 and r2 answer, plus
    whatever else arrives meanwhile.
  - This differs from his 2026-09-17 sketch for a cache-off, relay-off subscription ("new events
    we didnt have before in the cache"): repeats reach it too. That serves his 2026-10-17 "give me
    alice's **current** kind:0" need.
  - **What it writes.** Its events are still written to the cache, as every accepted event is:
    "cache:off just means "don't read from the cache"" (2026-10-12, fava-event-store).
  - **Cost.** A `backfill: bool` on `FavaObservations::observe`, plus the setter, which also sets
    `groupable(false)` and clears `accepted_staleness`.

  *Proposed API, scenarios.* These assume this branch's `Filter` handle
  ([fava](fava.md) A32) and `follows` over `Values`
  ([Protocols](protocols.md) A28).

  ```rust
  // Alice logs in with an nsec and opens her follows feed (Feed holds its subscriptions)
  fava.log_in(Arc::new(LocalSigner::try_from(fava_nip19::decode(nsec)?)?));
  let notes = Filter::new().kinds(KIND_TEXT_NOTE).authors(follows(&fava, fava.current_pubkey()));
  let feed = Feed::new([fava.subscribe(&notes)]);

  fava.log_in(alice_work);   // switch: the feed shows work's follows; publishes sign as work
  fava.log_out();            // no pubkey: no authors, no REQ; an unsigned publish fails NoSigner

  // Read-only as Bob, in one view, or the whole app
  let bobs = Filter::new().kinds(KIND_TEXT_NOTE).authors(follows(&fava, [bob]));
  let bob_feed = Feed::new([fava.subscribe(&bobs).with_session(bob)]);
  fava.log_in(bob);          // a PublicKey: the app reads as Bob, publishing fails NoSigner

  // Several sessions at once: one logged in, the others named per operation
  fava.publish(memo).with_session(alice_work).start()?; // memo: Arc<Event> by work's key

  // Relay settings only, as whoever is logged in
  let pinned = fava.subscribe(&notes).only_on_relays([relay_x]).start();
  let cached = fava.subscribe(&notes).use_relays(false).start();   // cache only
  let fresh = fava.subscribe(&notes).skip_cache().on_relays([relay_x]).start(); // relay answers only

  // Publish as Bob to relay X, one line
  fava.publish(unsigned_by_bob).with_session(bob_signer).only_on_relays([relay_x]).start()?;
  ```

  - `with_session(bob)` on Bob's read-only feed only matters for AUTH once that is built.
    `follows(&fava, [bob])` already reads Bob's list.
  - The last line publishes an unsigned `Arc<Event>` whose author is Bob, which
    fava-publications signs with the session's signer. Another author fails with
    `SignerMismatch`.

  *Cost.*
  - **Call sites.**
    - `.scoped(`: 121 matches in `crates` and `examples` (37 in `.rs`, 52 in REPL `.txt`
      scripts, 32 in `.md`). `.with_signer(`: 91 (37 in 10 `.rs` files, 35 `.txt`, 19 `.md`).
      Each `x.scoped(Scope::new().with_signer(s).with_on_relays(r)).subscribe(f)` becomes
      `fava.subscribe(f).with_session(s).on_relays(r)`. `apply(Scope::new().with_signer(s))`
      becomes `log_in(s)`.
    - Every `fava` publish gains `.start()` (`.publish(`: 48 `.rs`, 26 `.txt`, 18 `.md`, some
      not fava's), and query sites gain `.get()`.
    - `Fava::new(` loses its `signers` argument: 25 `.rs`, 6 `.md`.
    - Tests that build `ResolvedScope::from(Scope::new()..)` move to the plain `Scope`'s
      constructor: fava-subscriptions (10), fava-publications (21),
      fava-publications-store-json (2), fava-events (6).
    - Most edits are in the REPL scripts and READMEs. Roughly 300, all mechanical.
  - **`fava`.**
    - Out: `Scoped` and the defaults machinery.
    - In: setters on `SubscribeBuilder`, and new `PublishBuilder`, `QueryBuilder` and a `sign`
      builder that is a future.
    - In: `log_in`, `log_out` and `current_pubkey`.
    - `Fava::new` loses `signers`.
    - About +250 / −300 lines.
  - **`fava-scope`.** About −300 lines: the partial `Scope`, `Setting`, `apply`, `root` and their
    tests go. `ResolvedScope` is renamed `Scope` and keeps a constructor, and `Account` becomes the
    public `Session`.
  - **`fava-publications`.** One method, called by `log_in`, that binds a signer to restored
    publications by author and resumes them, replacing `start_delivery`'s `signers`. The record
    field rename. About 60 lines with tests.
  - **`fava-follows`.** `follows(&Fava, ..)`. Its tests pin a relay with `scoped` today
    (lib.rs:290), so they gain a `Fallback` router dev-dependency.
  - **`fava-feed`.** The page pin becomes `.only_on_relays`.
  - **`fava-router-outbox`.** Two sites change.
  - **REPL.** The `Scope` bindings and every `$scope` script are rewritten.
  - **Specs.** This file's Design and A1–A27 are rewritten around the plain `Scope`; [fava](fava.md)
    A6–A8, A22, A26, A27 and A29; [Authentication](authentication.md) A11–A13;
    [fava-signer](signer.md) A4; [fava-publications](publications.md) A40–A41; e2e A73.

  *A follow does not reset a feed.* The user, asked whether a follow change should reset the
  loaded pages: "no". [fava-feed](feed.md) A20 does this (build step 6, built):
  - the head follows the filter;
  - the new author's recent events join through the head's new REQ;
  - each loaded page refilters from the cache, so cached events of the new author in its window
    join;
  - an unfollowed author's events leave.
  Older events of the new author that only the relays hold are not fetched into the loaded pages,
  per his "let's not worry about how these changes affect pagination". Blocks still reset at once:
  the 2026-06-19 "perspective changes should reset the window (i.e. if I block someone …)" holds
  when a block feature is built.

  *Build plan, smallest landable steps in dependency order.* Each step is one mergeable change.
  1. **Empty sets match nothing.**
     - [fava-primitives](primitives.md) A19 adds `matches_nothing()`.
     - The SQLite store turns an empty set into a false condition, and the store conformance case
       flips.
     - fava-subscriptions A48: such filters are not sent.
     - Touches: fava-primitives, fava-event-store-sqlite, fava-subscriptions. No dependencies.
  2. **`fava-router-app` restored** ([fava-routing](routing.md) A11).
     - `AppRelays::new(relays)`, fixed.
     - Adds the crate's files the way `fava-nip51` did (a45cc7d5): the workspace member in
       `Cargo.toml`, `Cargo.lock`, `MODULE.bazel.lock`, `BUILD.bazel`, a README, and the crate
       tables in [Boundaries](boundaries.md) and [Product](product.md).
     - Adds an `AppRelays` value to the REPL beside `Fallback`.
     - No dependencies.
  3. **`skip_cache()` on `subscribe`.** The backfill flag in fava-observations, plus the setter
     on today's `SubscribeBuilder`. No dependencies.
  4. **`FilterSnapshot` rename** ([fava-primitives](primitives.md) A20). Workspace-wide and
     mechanical.
  5. **The app's `Filter` handle** ([fava](fava.md) A32).
     - Adds `Filter`, `Values` and the single always-live `FilterInput`. `observe` spawns nothing
       for a closed input.
     - fava-feed reads `FilterInput::filters()`.
     - The REPL's `live_author_filters` goes.
     - After 4.
  6. **Feed window kept across a change** ([fava-feed](feed.md) A20). fava-feed. After 5.
  7. **`follows` over `Values`** ([Protocols](protocols.md) A28).
     - Adds the outside-follow test (Protocols A29).
     - fava-follows. After 5.
  8. **Sessions and log-in (built 2026-11-02).**
     - `Account` becomes `Session`, and `PublicationRecord.account` is renamed.
     - `Scope::with_signer`/`with_account`/`clear_account` become `Scope::with_session` and
       `clear_session`, kept for per-operation overrides until step 10.
     - Adds `Fava::log_in`, `log_out` and `current_pubkey`.
     - `Fava::new` drops `signers`, and fava-publications' bind-and-resume replaces them.
     - The account part of `apply` goes, so `log_in` is the one door for the current session.
     - Touches: fava-scope, fava, fava-publications, fava-publications-store-json, tests, the REPL.
     - After 7.
  9. **`publish(..)` builder (built 2026-11-02).** `publish(event)` returns a builder ending in
     `.start()`, replacing the direct call in place; the REPL and READMEs follow. No second door.
  10. **Chained settings, no handles (built 2026-11-02).**
      - Adds the relay setters and `with_session` on both builders, and `query(..)
        .only_on_relays(..).get()`.
      - Deletes `Scoped`, `scoped`, `default`, `apply`, `defaults`, `Scope::root` and the partial
        `Scope`. `ResolvedScope` becomes the plain `Scope`.
      - Moves to the new form: `follows(&Fava, ..)`, fava-router-outbox's two handles, and
        fava-feed's page pin.
      - The REPL's `$scope` scripts and `/scope apply --relay` (e2e A26) move to chained setters
        and `AppRelays`, including `modules/fava.rs` and
        `showcase/replaceable-update` with its README.
      - READMEs are migrated: about 300 mechanical edits.
      - After 2, 8 and 9. It lands as one change, because either half alone leaves two doors.

- A20. **Always-read storage (2026-10-17; superseded for reads by A28's `skip_cache()`,
  2026-11-02).** Remove the source `cache` field and its resolved
  getter/default. All reads include the supplied cache and unfinished fava-publications. `relays`
  still determines whether an observation creates relay work; stored matches do not suppress
  that demand. This replaces A1/A3's cache field/default and A7/A8's bypass mechanics.

- A21. **Scope is built with methods (2026-10-28).** The user approved building a scope as
  `Scope::new().with_account(bob).with_on_relays([relay1])` (now `with_signer`, A26) while reshaping the e2e REPL to expose fava's
  public methods one to one: "we are doing this exercise also to model what the fava crates dsl
  should look like; so whatever is unconfortable here is feedback to improve the fava crates".
  `Scope::new()` sets nothing; `with_account(PublicKey)` (now `with_signer`, A26), `with_use_relays(bool)`,
  `with_on_relays(relays)` and `with_exclusive_relays(relays)` (named so in A25) set one setting each, and
  `clear_account()` and `clear_exclusive_relays()` remove an inherited value. The methods are
  the only way to build a scope (agent decision, one way to do a thing): its fields are private,
  `Sources` and `Update` are removed, and `Scope` has no `Default` and no serde. Its getters are in
  A23. `with_on_relays([])` clears inherited
  on-relays because an empty set is their root default; `with_exclusive_relays([])` is still an empty
  exclusive set that suppresses routers (A4), so only `clear_exclusive_relays()` restores
  routing. This replaces the `{ account, sources: {...} }` shape of A1 and A2 and the user's
  earlier object-literal sketches of a scope.
- A22. **An exclusive set clears on-relays and is the whole read admission (2026-10-28).** The
  user: "exclusive_relays should clear on_relays, the "only ask relays A, B, C but also accept
  events from relays A, B, C, D" is YAGNI, we can drop that support". `Scope::with_exclusive_relays(..)`
  also sets `on_relays` to the empty set, so "only this relay" is
  `Scope::new().with_exclusive_relays([relay])`, and an inherited on-relay set does not come back when
  an inner scope later calls `clear_exclusive_relays()`. Under an exclusive set, reads admit only
  events a relay in that set accepted or showed (A6); on-relays take no part in work, publication
  or admission. A `with_on_relays(..)` given after `with_exclusive_relays(..)` is kept and has no effect
  until the exclusive set is cleared (agent decision: last write wins per setting, and
  `on_relays` does not clear the exclusive set, which the user did not ask for). There is no
  separate admission projection: `ResolvedScope::exclusive_relays()` is both the network work set
  and read admission, and `admitted_relays()` is removed. This replaces the 2026-10-07 read
  admission union (A6, A19) and A4's "without rewriting either relay set".
- A23. **`Scope` getters (2026-10-28).** The user: "add getters, clean the repl". A `Scope`
  reads back what it sets: `account() -> Setting<PublicKey>`, `use_relays() ->
  Option<bool>`, `on_relays() -> Option<&BTreeSet<RelayUrl>>` and `exclusive_relays() ->
  Setting<&BTreeSet<RelayUrl>>`. `Setting<T>` is `Inherit`, `Set(T)` or `Clear`; it is also the
  scope's own storage for the two clearable settings, so there is one representation. The
  non-clearable two use `Option` (`None` inherits), since a `Clear` there could not happen. The
  `get_` prefix was an agent decision, removed in A25. Callers that
  show a scope read these instead of keeping a copy; the e2e REPL keeps only the `Scope`
  ([e2e apps](e2e-apps.md) A74). This replaces A21's "`Scope` is write-only".
- A24. **`Scope::root()` (2026-10-28; goes with `Fava::apply` under A28).** The user: "ok, Scope::root() is good". `Scope::root()`
  builds a scope that inherits nothing from the app's defaults (`fava.apply(..)`): every setting
  is set to the root default (A3: account cleared, `use_relays` true, `on_relays` empty,
  `exclusive_relays` cleared), and builder calls after it change only what they name.
  `Scope::new()` still sets nothing and inherits all. Callers that reset fields one by one to
  escape inherited defaults use `root()` instead: a watch of local data only is
  `Scope::root().with_use_relays(false)`, and "only this relay, no account" is
  `Scope::root().with_exclusive_relays([relay])`. The getters of a root scope read `Set` / `Some` /
  `Clear` for every setting (A23). `ResolvedScope::from(Scope::root())` equals
  `ResolvedScope::default()` (agent decision: one definition of the root defaults).
- A25. **`Scope` method names are Rust-idiomatic (2026-10-28).** The user: "yes, switch interfaces
  to whatever is rust-idiomatic". Getters drop the `get_` prefix (Rust API guidelines C-GETTER):
  `account()`, `use_relays()`, `on_relays()`, `exclusive_relays()`. The consuming builder setters
  take `with_`: `with_account(..)`, `with_use_relays(..)`, `with_on_relays(..)`,
  `with_exclusive_relays(..)`. `clear_account()` and `clear_exclusive_relays()` keep their names
  (agent decision: `clear_` already reads as an action). This replaces the names in A21 and A23; A26 renames the account methods to `with_signer`, `clear_signer` and `signer`; A27 restores `with_account` and `clear_account` and makes `account()` the getter.
- A1. `Scope` holds an account (a signer, `Arc<dyn Signer>`, A26, or a bare `PublicKey`, A27), whether relay work is on, and `on_relays` and
  `exclusive_relays` (sets of `RelayUrl`), set through its methods (A21).
  There is no routing parameter, relay type, policy type, session or recent-check field in it.
- A26. **The scope carries the signer (2026-10-28).** `Scope::with_signer(Arc<dyn Signer>)`
  replaces `with_account(PublicKey)`, `clear_signer()` replaces `clear_account()` and `signer()`
  replaces the `account()` getter on `Scope`. The account is derived and never stored twice:
  `ResolvedScope::signer()` is the signer and `ResolvedScope::account()` is its public key, which
  is the account a read or publish runs as ([Authentication](authentication.md) A12). A scope with no signer
  is read-only (A27 adds the bare-key account, also read-only). `ResolvedScope` compares signers by identity (the same object) and is neither
  serializable nor hashable: no hash-keyed scope exists, and a publication record keeps only the
  account ([fava-publications](publications.md) A41). `fava-scope` depends on `fava-signer` for the
  trait. The other fields and A21's rules are unchanged.
- A2. Every setting is partial: one the scope does not set inherits. `account` and
  `exclusive_relays` also need "clear", which `clear_account()` and `clear_exclusive_relays()`
  give (A21, A27).
- A3. The root defaults are: no account (neither signer nor key), `relays` true, empty `on_relays`, no
  `exclusive_relays`. A scope with no account names none, and signing under it fails (A12).
- A27. **A scope can name an account without a signer (2026-11-02).** The user: "I want to add
  read-only support so I can do something like use a scope from the point of view of some npub".
  Related wish, 2026-07-23 ([wanted capabilities](../notes/wanted-capabilities.md)): "read only
  sessions … $currentPubkey changes". The scope has one identity setting, a private
  `enum Account { Signer(Arc<dyn Signer>), Key(PublicKey) }`. `Scope::with_signer` sets
  `Signer`; `Scope::with_account(PublicKey)` sets `Key`; `clear_account()` replaces
  `clear_signer()` and removes either; `Scope::account() -> Setting<PublicKey>` replaces
  `Scope::signer()` (the public key of whichever is set). Read-only means
  `ResolvedScope::signer()` is `None`: no flag, no `is_read_only()`, no fake signer.
  `ResolvedScope::account()` is the signer's key or the bare key, the account reads run as (A12). Publishing an unsigned event under a read-only scope fails at once
  with `PublishError::NoSigner` (the user's 2026-09-07 ruling), and `Scoped::sign` with
  `SignError::NoSigner`. `ResolvedScope` equality: a key by value, a signer by identity,
  `Signer(bob)` never equal to `Key(bob)`. `Fava::apply(Scope::new().with_account(bob))` makes the
  defaults, and everything following `Fava::defaults()`, read as Bob. The REPL binds
  `with_account` (an npub works). Agent design, reviewed.
- A4. fava-scope applies supplied values as given; the only implied change is that setting an
  exclusive set clears on-relays (A22). `on_relays` is
  additive for reads and writes. `exclusive_relays` suppresses routers, including when empty. The 2026-10-07
  answers replace the previous default-off normalization.
- A6. With `exclusive_relays`, reads admit an event a relay in that set has accepted (`OK`
  true) or shown (returned it on a REQ), or that an active publication currently intends to send
  there. fava-publications owns the plans; the shared cache keeps the temporary intended
  association in memory, separately from confirmed provenance (2026-11-09,
  [fava-event-store](event-store.md) A54). Removing an intention withdraws only that association;
  confirmed associations remain. Unrestricted reads remain optimistic. The ordinary filter,
  retention, replacement, deletion and expiry rules apply, with global coordinate selection
  unchanged. The 2026-10-07 mixed-set union was dropped on 2026-10-28 (A22). For publication,
  `exclusive_relays` is the
  complete destination set: it overrides `on_relays` and consults no routers, per the user's
  2026-10-07 correction. With no exclusive set, `on_relays` supplements destinations routers
  discover incrementally. An empty exclusive publication set is `PublishError::NoDeliveryPath` (A10).
  fava-scope owns this selection policy; the facade delegates the canonical `ResolvedScope`.
- A7. Replaced by A20.
- A8. fava-publications contributes matching ordinary query records alongside the cache, subject to A6's
  exclusive-relay membership. Later destination, signature and relay changes use the ordinary
  synchronous event input. The former open question about a no-cache query is replaced by A20.
- A9. `relays` false means no relay work: reads open no REQ and consult no router, whatever
  the relay sets say. Otherwise an exclusive set is the entire network demand; without one,
  network demand is `on_relays` plus destinations routers discover incrementally.
- A10. A publish needs relay work enabled and either a non-empty exclusive set or no exclusive
  set (so routers may discover destinations, whether or not `on_relays` is non-empty);
  fava-scope derives this as `has_delivery_path()`.
  Otherwise it is refused with
  `PublishError::NoDeliveryPath` before anything else
  happens. The scope itself stays valid; the refusal belongs to publishing
  ([fava-publications](publications.md)). Protocol helpers never add a relay or remove exclusivity to
  avoid it. The user's 2026-09-18 "there is "local-only" publication" is read as "there is no
  local-only publication", from the rest of that sentence.
- A11. `Fava` is cloneable; its clones share one set of defaults behind a mutex. `apply` merges
  into them atomically. `scoped` copies them, applies the `Scope`, and returns a `FavaHandle` that
  never changes afterwards; later `apply` calls change neither existing handles nor admitted work.
  Each ordinary `Fava` operation copies the defaults when called. Keeping `Fava` cloneable is the
  agent's recommendation, which the user accepted ("ok", 2026-09-24 17:44).
- A12. The scoped account (a signer's public key, or a bare key under A27) is the account a scoped
  read or publish runs as. It uses the relay's connection authenticated as that account if there
  is one, otherwise the relay's unattributed connection; a relay has one connection per URL until
  one authenticates ([Authentication](authentication.md) A11 to A13, 2026-11-02, reversing the
  per-`(URL, account)` connections of 2026-09-18). The scope's signer is also the only signer
  `Scoped::sign` uses, whatever the event's `pubkey`; a scope without one (no account, or a bare key) fails signing with
  `SignError::NoSigner` ([fava-signer](signer.md)). It never filters results:
  events read over one account's connection are visible to every scope. An already signed event
  keeps its author. Visibility across accounts is the user's (2026-09-11 15:42, item 9); the user's
  earlier-repository agreement that "NIP-42 visibility is connection-scoped" (2026-08-17) does not
  change it.
- A13. An operation's settings reach the queries nested in its filter fields: the session resolved
  at start, `skip_cache`, `use_relays` and the relay sets, unless the nested query chains its own
  (built 2026-11-03: a `LiveQuery` is a description the holding subscription starts, [fava](fava.md)
  A31, A38). Protocol helpers that start their own subscription still run under the shared defaults.
  The user's requirement is that the outer scope applies to the nested queries.
- A14. `watch` is `subscribe` with relay work disabled, through the same code path.
  `query` reads the current event level once and never opens relay work.
- A15. A protocol crate composes ordinary operation builders. The 2026-11-09 simple-group
  publishing operation adds its `h` rows and returns `fava.publish(draft).only_on_relays(relays)`;
  the app calls the ordinary builder's `start()`. Its relay union consults no routers.
  Simple-group reads likewise use ordinary exclusive-relay operations. The crate owns its
  protocol rows, not settings resolution or publication lifetime ([Protocols](protocols.md)
  A13–A17).
- A16. Relay sets in a scope are fixed values, never `Live`.
- A17. A read with an empty exclusive set opens no REQ and no router and admits no event (A22).
  A read that observes events from given relays without asking them is
  `with_use_relays(false).with_exclusive_relays(relays)` (A9). An empty exclusive publication set has no
  delivery path.

- A18. The 2026-10-07 answers settle the shared policy for reads and writes: remove the
  routing parameter, make explicit relays additive, and let exclusive relays suppress routers.
  The Rust context and caller APIs implement that policy without the former flag, normalization
  or conflict-error plumbing.
- A19. The resolved `Scope` is the canonical fixed input to fava-publications and fava-subscriptions;
  separate copies of its account/relay fields are removed. fava-scope derives one work set
  (exclusive when supplied, otherwise on), router participation (relay work enabled and no
  exclusive set), delivery path (relay work enabled and either a non-empty work set or router
  participation; the input to A10's refusal); read admission is the exclusive set itself
  (unrestricted without one; A22).
  The facade passes `exclusive_relays()` to fava-observations as admission, which matches the
  event's confirmed and current intended relays against it (A6).
  Applying a `Scope` and creating a scoped fava handle are infallible. Converting a partial `Scope`
  to a resolved `Scope` applies it over root defaults; no normalization history is retained.

## Design

### `Scope`

`fava_scope::Scope` is one plain, fully resolved operation context (A28). Apps never build it;
`fava` fills it from an operation's chained settings and the logged-in session when the operation
starts, and hands it to fava-subscriptions and fava-publications:

```rust
impl Default for Scope { /* no session, relay work on, no on-relays, no exclusive set */ }
impl Scope {
    pub fn with_session(self, session: impl Into<Session>) -> Self;
    pub const fn with_use_relays(self, use_relays: bool) -> Self;
    pub fn with_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    pub fn with_exclusive_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self; // clears on_relays

    pub const fn session(&self) -> Option<&Session>;
    pub const fn signer(&self) -> Option<&Arc<dyn Signer>>;  // None when read-only
    pub const fn uses_relays(&self) -> bool;
    pub const fn on_relays(&self) -> &BTreeSet<RelayUrl>;
    pub const fn exclusive_relays(&self) -> Option<&BTreeSet<RelayUrl>>;
    pub fn work_relays(&self) -> &BTreeSet<RelayUrl>;
    pub fn uses_routers(&self) -> bool;
    pub fn has_delivery_path(&self) -> bool;
}
```

- The `with_*` methods exist for the owner crates and their tests. The app's door is the builders
  (below).
- `session`: who reads and publishes run as; a signer signs unsigned publications (dropped
  immediately once signing settles) and a bare key only reads (A12, A26, A27, A28). Neither
  `SubscribeBuilder`, `fava-subscriptions`, `LiveQuery`, nor post-signing `fava-publications`
  retains a scope's `Arc<dyn Signer>` (`SubscribeBuilder::with_session` and
  `LiveQuery::with_session` normalize directly to `Session::ReadOnly`); NIP-42 AUTH receives only
  the acting account (`Option<PublicKey>`) and obtains signers in `AuthenticationPolicy`
  ([Authentication](authentication.md) A4, A19).
- `uses_relays`: whether the operation does relay work at all (A9).
- `on_relays`: explicit relay work plus incremental router destinations when there is no exclusive set.
- `exclusive_relays`: the complete relay set: network work, publication destinations and read
  admission, with no router discovery. Setting it clears `on_relays` (A6, A22).
- `work_relays()` derives exclusive-or-on targets; `uses_routers()` derives discovery participation;
  `has_delivery_path()` derives whether a publish has anywhere to go (A10). `exclusive_relays()` is
  also read admission (A22). fava-scope applies supplied values directly, without normalization or
  rejection (A4, A19). `fava-scope` depends only on `fava-primitives` and `fava-signer` and owns no
  runtime.

### Builders

`Fava` has no relay settings of its own and no handle. Its operations are builders, and their
settings are chained on them (A28):

```rust
// Illustrative.
let sub = fava.subscribe(&filter).on_relays([relay1, relay2]).skip_cache().start();
fava.publish(event).only_on_relays([relay1]).start()?;
let events = fava.query(&filter).only_on_relays([relay1]).get();
let signed = fava.sign(note).await?;      // as the logged-in session
```

- `subscribe` and `publish`: `on_relays`, `only_on_relays`, `use_relays`, `with_session`. Each
  replaces its earlier call; `only_on_relays` wins over `on_relays` whatever the order. `subscribe`
  also has `skip_cache()` (A28).
- `query`: `only_on_relays` (read admission) and `.get()`.
- The terminal (`start()`, `get()`, the `sign` future) resolves the `Scope`: the chained session, or
  the one logged in then.
- There is no `only`, `via` or `no_relays`, `Request` carries no relay selector, and a publication
  input is an ordinary `Arc<Event>`. Relays an app always wants are an `AppRouter` router
  ([fava-routing](routing.md) A11), not a default.

### Reads

The facade composes a [fava-observations](observations.md) view with
[fava-subscriptions](subscriptions.md) network demand. It passes read admission to fava-observations and
the resolved `Scope` to fava-subscriptions.
`subscribe` asks the scope's work relays and, without exclusivity, routers' incremental destinations.
A passive live read uses `subscribe` with `use_relays(false)`. `query`
reads the current event level without opening relay work.
Results under exclusivity are limited to the exclusive set (A6, A22); all reads include available stored matches
and unfinished publications (A20), unless `skip_cache()` (A28). A session's reads use the relay's
connection authenticated as that key if there is one, otherwise its unattributed connection
([Authentication](authentication.md)).

Chained settings cover the operation they are chained on and the `LiveQuery`s in its filter
fields, such as `fava_follows::follows(&fava, …)` ([fava](fava.md) A38): a nested query inherits
the session, `skip_cache`, `use_relays` and relay sets unless it chains its own. A set an app
started with `start()` runs under the settings it was started with.

### Publishing

`PublishBuilder::start` passes the resolved `Scope` to [fava-publications](publications.md).
The scope chooses its first destinations: the entire exclusive set when supplied, otherwise
`on_relays`. Without exclusivity, routers keep adding destinations incrementally. With no delivery path the publish returns
`PublishError::NoDeliveryPath` (A10).

### Protocol helpers and routers

A protocol crate that needs relays can prepare its protocol rows and return an ordinary
operation builder with those relays already chained (A15). `fava-simple-groups` supplies its `h` rows
and complete publication relay set through the group-owned operation:

```rust
// Illustrative.
group.publish(&fava, builder).start()?;
```

Routers use the same builders as app code: the outbox router watches cached relay lists with
`.use_relays(false)` and asks each indexer with `.only_on_relays([indexer])`, which needs no
inherited on-relays cleared ([fava-routing](routing.md)).
