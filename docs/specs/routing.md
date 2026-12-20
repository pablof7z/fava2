# fava-routing

Which relays a read or a publication goes to when the app does not name them: the app's ordered
routers and the route they build. How a subscription turns its route into relay work is in
[fava-subscriptions](subscriptions.md); how a publication sends to its route is in
[fava-publications](publications.md); `on_relays`, `exclusive_relays` and relay-work selection are in
[fava-scope](scope.md); REQ sharing and connections are in [fava-relay and fava-relay-pools](relays.md); building `Fava` is in
[fava](fava.md).

## Requested

### Before fava2 (NMP and fava sessions)

These are the user's directions from the earlier `~/Work/nmp` and `~/Work/fava` sessions, quoted
where they still bear on fava2's routing; directions about NMP-only code are not quoted.

> … I also mentioned only `authors` but the same concept is for `p` tags -- i.e. if the user publishes an event p-tagging a user we need to publish AS WELL in the relay they expect in their 10002 (to a limit, if an event has more than 10 p-tags or if the event is a kind:3 or kind:1xxxx we don't publish in their inbox relays)

2026-07-11 07:27, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`. Changed on 2026-12-03
09:08 (below): keeps excluding `kind:3` and list events regardless of `p`-tag count, and lowers the
non-list limit from more than 10 to 5 or more (`>= 5`).

> … yes #9 needs addressing, localhost, 192.168, tor-relays, relays like nostr.wine/$npub (yes, people do that) …

2026-07-12 14:55, Claude Code session `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`. In NMP, answering
item 9 of an agent's review list on relay URLs; the archive of this session holds only the user's
messages, so the item's wording is lost. The first of the entries on local and private relay
addresses; changed on 2026-09-24 08:17 (below): local addresses are not filtered for now.

> … all we're doing is telling to NMP "I need to retrieve whatever is nevent1... or naddr1..., npub1, nprofile1... and let NMP deal with relay hints in the bech32, outbox, cache, replaceable versions coming out of order, deleted events, etc …

2026-07-12 18:06, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`. Said while discussing
content rendering in NMP. It asks the library, not the app, to use NIP-19 relay hints and outbox
when fetching a referenced event.

> … that naddr1 could have no relay hints in the bech32, but it could have an author who has a 10002 in some of the indexers and would allow us to find which relay that author uses and retrieve the article from there (obviously all this would just be standard NMP, not the gallery app). …

2026-07-12 19:28, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`. Describing a showcase app
that uses only two indexer relays.

> … 3. bare. It is not only overengineering; it's wrong for many other reasons; it's not just nip29 that should say "publish event x to relay y", an app might offer a "publish this event to relay: [_user_input_here_]" -- there are many many reasons to publish to a specific relay instead of outbox. Or for example a nmp-wiki crate that implements wikis might publish to the user's preferred "wiki relays" kind instead of their nip-65/outbox kind. Or a nip-17 crate should publish to the user's DM relays. There's tons and tons of reasons for this besides nip29! …

2026-07-28 20:16, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Answering an agent's
question 3 of four, on the type for a publish destination relay.

> to be even more clear:
>
> the app should be able to say "publish this event" and it would default to using outbox. "publish this dm" and it would use nip17 routing, without the app having to say which are the nip17 relays that should be used -> the nip17 crate provides the relays that need to be used for communication between two pubkeys. "publish this wiki" and nmp-wiki would provide an overridable relay that respects the underlying user's wishes. "publish this kind:1 to this nip29 group" and the nmp-nip29 crate would route to which group (h tag and relays) it belongs to. Or the app might say "publish this event to this exact relay I'm giving you". It just might be, for example, that the user sees a cool event from someone they follow and they right click in their app and decide to publish that exact signed event, as-is (i.e. signed by the user they follow) to their own personal archive relay.

2026-07-28 20:23, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. fava2 has no NIP-17
or wiki crate; the rule it states (outbox by default, a protocol crate supplies its own relays, or
exact relays from the app) is the one fava2 keeps.

> I think it's absolutely not required, all that should we might say is what routing to use: "nip17", "outbox", "nip29", "explicit" (meaning the app says explicitly which relays to use and that is that no matter what else happens), "draft" (yes, nmp-draft should provide its own routing)... whatever and at publish time, including after a crash, when the app is restarted or whatever and we decide that we want to publish the stuff or when the app comes back online and the unpublished event queue starts getting drained calculations according to whatever routing has been decided is performed
> …
> I don't know if these "nip17" or "nip29" or "drafts" label are even needed or not, ideally that's not something the app has to concern itself with and it's either "figure it out how to route whatever I'm publishing" or "use these exact relays"; but the idea is that at publish time things just work

2026-07-28 20:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Answering an agent's
reply to the user's question why a write-routing type carried an author relay list.

> … Perhaps that's what routing actually is, just a way to turn an item that has Auto in the queue to something that has Explicit on the queue.
> …
> I don't know, these are just ideas, not sure what's the right approach, but I think this design trends things in more modular and less chaotic, less imperative ways. …

2026-07-28 20:56, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. An idea, not settled;
fava2's route is a live set instead (A7).

> an outbox can end too; for example, if the user is p-tagging 3 users and only one of them has a 10002 and we know the other two don't have one, once we have the relays we'll publish to for the author's own relay + any app relay + some of the 1-p-tagged-user that did have a 10002 then the outbox item is consumed.

2026-07-28 21:00, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Whether fava2 can
say a routed publication is done: not met by master ([Requested, not met by master](#requested-not-met-by-master)).

> update your notes; because yes, this stuff is needed too
>
> and "do we have a 10002 for these three users" is very knowable: the moment we receive EOSE from the indexer relays we use we know, one way or another, whether we have a 10002 or not.

2026-07-28 21:03, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> … 2. the routing that happens in nip17, per this example, when the app comes online it sees "oh, we need to route this dm through nip17", nip17 the says "ok, which one are the relays of the parties? ah, ok, relay 1 and 2". So yes, in that sense, the nip17 crate must perform a query from the network; of course.
>
> 3. yeah, once we know "this event goes in relay 1, 2 and 3" it's been routed; it might have not been published and it sits on the publishing queue, but it's been routed. Whether you consider that "done" it depends on your position; it's done in terms of routing.
>
> 4. Yeah, a DM that's been published while we were offline and we didn't know a dm relay list for that user doesn't exist it's a failure; there's no way to know that at acceptance time in the same way that we can't know if the user says "when you go online publish this to wss://non-existent.com" -- all we can do is provide via the nip17 crate a "what will this compute to" so that apps can easily show which relays would be used for a certain communication, for example, such that they can disable the send button when a relay cannot be determined for one of the parties. …

2026-07-28 21:19, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Answering an agent's
four questions on NIP-29 and NIP-17 routing. The route preview of item 4 does not exist in fava2
(A23).

> … Yes, of course I didn't mean that nip17 should introduce a separate querying approach, parallel to the existing querying system! I meant that any routing crate should use the querying system to retrieve the data they need! …

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> … 2. preview route should probably stay one shot, yes; since the preview would complete once we EOSE from the relays anyway, so the "400ms later bob's 10050 arrives would imply that bob actually published their 10050 400ms after we checked for it, not that the relay responded *after* we checked -- that doesn't mean we can't offer an observeRoutePreview …

2026-07-28 21:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Answering an agent's
question 2 of six, on the route preview (A23).

> … do we wait for routing to complete before we start sending the event?
>
> Imagine this: I publish an event, it p-tags 5 pubkeys. So it will be sent to the app-relay (if configured), it will send it to my own write relay, and it will retrieve the relays of the 5 pubkeys I p-tagged to publish in their inbox relays, right? Additionally, if the event I'm publishing is e-tagging an event I found in some other relay it might (does it?) publish my event ALSO to that relay (do validate all this stuff I'm saying is correct, on the default (outbox) routing logic)
>
> now the question, say the indexer I use is currently down. I have my write relays, I have the read relays of 4 of the pubkeys but I don't currently have the write relay of the 5th pubkey I p-tagged. So I don't know (yet) the relay I should publish to for them.
>
> So what happens? Does it publish in the app relay, my write relay, the relay where I found the parent event, the read relay of the 4 pubkeys **immediately** and it will keep trying to find the 5th pubkey's relay until the indexer is back online?

2026-08-11 10:05, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. After pasting an agent's
explanation of NMP's queues.

> … that means that we don't publish to a relay where we first read the event we are replying to? that's a bug if that's the case and we need to add a BDD to cover it

2026-08-11 15:38, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. An agent had said NMP's
outbox resolver keeps only `p` tags and never reads the parent `e` tag. In fava2 the parent's relays
come from `RelayHints` (A11, A26).

> 1. what happens if one of the tagged pubkeysh as 1000 relays in their inbox relay list? will we try to write to all of them? we shouldn't -> we should select max 2, prioritizing the relays that we are already connected or that we will have to connect to; not sure what's the right insertion point for this, probably on the way back from resolve_outbox to whatever will use that will decide what to do with the data, basically we want to say something like "we need to publish this event for this pubkey x in two of their relays, their relays are a, b, c, d and e" and perhaps we just published that same event on relay "b" because pubkey 2 ALSO had that relay there, so perhaps we try "a", but then we see that "a" is not actually connecting so we try "c" -- I don't know, this is pretty complex, so I leave it to you; this is not critical either, but we certainly shouldn't just publish to ALL the relays a 10002 event instructs us to because then we would make NMP apps very easily DoSed.
>
> 2. what happens if the user has blacklisted relay "a" in their relay blacklist nip-51 list -- even if pubkey 1 has that relay we shouldn't consider it -- but not even because the resolve_outbox should know about blacklisted relays, but whatever actually round robins publishing to relays could receive from the "connect to this relay" code that executes connections to ANY relay for ANY reason and we gate there and refuse with "blacklisted relay, won't connect"
> …

2026-08-11 18:07, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. Answering an agent's edge
cases. Item 1: `OutboxRouter` picks at most two read relays per recipient (A13). Item 2 puts a blacklist at the connection, not in routing; no blacklist exists.

> … 4. I wish we wouldn't leak terms line nip65 into app-facing code, can't we call it like NMPConfig(routing = outbox(indexerRelays)) or something like that? …

2026-08-12 11:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`.

> … 4. yes, I would say nmp-nip65 would be actually better named nmp-outbox (if that's what actually implement outbox routing) -- but we can revisit this later (though we should track it as something to consider in the future) …

2026-08-12 11:37, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Answering the agent's reply
to the previous item.

> but this is, in no way, specific to nip29, all relays we discover and evaluate need to folllow the same provenance checking; if a relay hint in an event points to ws://localhost we equally need to say "who pointed us to this relay? was it the very user via an event they signed? was it a relay explicitly provided (i.e. app relay, outbox relays), no? then not to immediately be trusted)

2026-08-12 19:05, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. An agent had proposed
tracking where each relay a NIP-29 group names came from. Changed by the entries below.

> nah, you are over-indexing, this is not a security vulnerability, I don't think, this is mostly, "don't make the user try to publish to ws://localhost because someone left a stupid relay hint or something" that's the "protection" -- we would otherwise query what? and do what? there's nothing for the "evil" user to exfilltrate if they "trick" us into publishing a reply to ws://127.0.0.1

2026-08-12 19:26, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`.

> this all sounds so YAGNI to me, ngl

2026-08-12 20:06, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Answering an agent's
estimate that relay provenance would touch five to ten central files.

> … let's explore more, what if it's by default, we never connect to localhost or 192.168.. etc, unless its app relay or indexer or something like that.
>
> That only leaves the user's own relays in whatever relay list we load (10002, 10050, 10009, etc) -- if that's the case, wouldn't we already be in some kind of known code path that we know we're working with the user's own relay list events? and if that's the case, can't we explicitly whitelist those relays from there? I don't know, it's just an intuition that that might be a plausible easier/simpler solution?

2026-08-12 20:34, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. The message opens "I
don't like it either.", answering an agent's reworked design in which every relay candidate carries
who declared it (the app, a signer, or the network) and one shared check admits a local relay only
from the app or the user's own identities. An idea. Changed on
2026-09-24 08:17 (below): local addresses are not filtered for now.

> we need to have a way to kick out writes that are waiting for a relay to show up; i.e. if a write intent wants to publish to r1,r2,r3 and r3 has been unreachable for a month, we can't let that write intent feel "incomplete" -- there should be a point where that write intent says "yeah, kinda done, we couldn't publish to r3" -- particularly important: if we're publishing to r3 because we p-tagged user1, who has in their nip65's read relays r2, r3, r4, r5, then we could say "ok, we wanted to publish to r2 and r3 so user1 would see it, we tried r3 but it wasn't accessible, so then we swapped to try r4, r5" none of them were reachable, so fuck that guy, he only gets it on r2.
> …
> this is fresh design, we're $whiteboard ing

2026-08-15 11:24, Codex session `01a004c2-081b-7292-832b-14358e906033`. An idea, not settled.
Swapping a recipient's unreachable relay for another is not built; a route only grows (2026-09-10
11:26, below).

> … I ALREADY FUCKING TOLD YOU THAT I WANT THE SIMPLEST DESIGN THAT ACCOMPLISHES AN APP NOT HAVING TO CARE PAST "NMP ACCEPTED THE FUCKING PUBLISHING" AND AN APP BEING ABLE TO SHOW THE RELAYS THE EVENT SHOULD BE PUBLISHED TO PER WHARTEVER FUCKING ROUTING WAS DECIDED, AND WHETHER/WHEN IT PUBLISHED TO THOSE FUCKING RELAYS …

2026-08-17 15:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Adjacent*
(publications): the relays routing decided for a publication are visible to the app.

> why not just have Demand( \<filter here>, relays: [ relay1, relay2 ]) and that's it? if there's no `relay` attribute then it's Auto... isn't that a lot simpler?

2026-08-17 20:13, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`.

> … yes, good! they should! they seem very stupid

2026-08-17 21:06, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. An agent said that if
"empty means route it" works, separate read-routing and write-routing types and half of the demand
type go away; the user agreed.

> by default: publish per outbox
> app relays ALWAYS FUCKING READ AND FUCKING WRITE IN THEM
> indexers: always publish kind:0, kind:3, kind:1xxxx events in them

2026-08-17 21:28, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The third line: `OutboxRouter`
sends those kinds to the indexers (A13).

> "Demand::outboxes" and "Demand::open" shouldn't exist, ""SourceAuthority::Public" shouldn't exist

2026-08-17 21:29, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> "AuthorOutboxes" NO! that's also made up! it's also bullshit that shouldnt exist!

2026-08-17 21:32, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. These two reject
named routing categories an agent had put in NMP's demand type; fava2 has none.

> app relays get read/published to when no explicit relay is provided

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> … author_route_needs or anything like it should not be part of it -- that's routing concern, publish is not concerned with how to route. …

2026-08-18 19:02, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. On the split of a
publishing crate.

> here's a scenario that I think should capture every piece of it:
>
> 1. user is offline
> 2. publishes an event using a remote signer that's not reachable => but the user still is able to see the event (although the app can mark that it hasn't been signed yet nor published anywhere)
> 3. the event p-tags 3 pubkeys, for 2 of them we know the relay we need to publish too, for the other we don't. THe app is also configured with one app relay.
> 4. the user exits the app.
>
> 5. the next day the user opens the app and goes online.
>
> what needs to happen:
>
> the unpublished event is seen as unpublished, the signer is contacted and a signature received, publishing to the known relays (app relay, p-tagged pubkeys' relays we have their relays for, the user's own relays, etc) begins. The p-tagged pubkey without a known relay is queried for its relays and, when/if resolved, published to that relay.

2026-08-18 20:47, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> the addressable event split IS COMPLETELY INCONSEQUENTIAL TO "WHICH RELAY SHOULD BE ASKED FOR THIS THING"

2026-08-19 11:51, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Reacting to an
agent's routing proposal that kept splitting reads of addressable events ("keep splitting for
addressed events?", same minute).

> COMPLETELY INCONSEQUENTIAL; IT'S A MATTER OF what authors are in the authors filter; and we need to send to the appropriate relays accordingly

2026-08-19 11:51, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> yes, almost, it's not "send each relay that filter"; if a user has 500 relays we don't send the REQ of that user to 500 relays -- we need to compute intersections that allow us to find the least number of relays that serve these queries, ideally with 2-overlapping relay per author

2026-08-19 11:53, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> RouterQueries, RouterObservation => no, why does this need a special vocabulary? why can't it just be the existing types for that? I don't like these "Router*" things, sounds like a hack

2026-08-23 19:07, Codex session `01a02ff6-64ec-7b92-9e1d-d6188d6b440f`. An agent had proposed new
names for how a router opens queries in fava.

> right, but isn't there a way for queries to say "I'm good with results that have been checked for freshness in the past x time"? so that if it has been checked in the past x time it wont hit the relay again?

2026-08-23 20:02, Codex session `01a03005-91d8-7e22-9917-70b0990ed09c`. An agent had said a warm
cached relay list still sends the outbox router to the indexers. An idea; changed on 2026-09-12
(below).

> [telegram] Exact query filter? Should be if a query was contained. No need for exact
>
> If query kinds 0 authors [1, 2] has been ran then kinds 0 authors [1] should match

2026-08-24 05:41, Pi session `01a03078-d129-7825-a2d9-4cfe4666ef31`. An agent had summarised a
plan for fava's outbox routing to reuse "recent, exact indexer completion evidence" and defined
`SourceCoverage` as proof that one relay session "completed one exact query filter via valid EOSE
at a known time", letting a max-age read skip that relay. The user answered that an earlier query
containing the new one should count, not only an exact match. Changed on 2026-09-12 (below): no
recent-check reuse in the primitives, only in the outbox router's own memory. Changed again on
2026-10-28: fava-subscriptions keeps recent relay checks per replaceable address
([fava-subscriptions](subscriptions.md#reusing-recent-relay-checks)).

> 1. there should (almost) never be two ways of doing the same thing -- for example in fava we had routing engines having a different way of querying relays that was different to how apps queried relays. That's an immediate tell of a bad design. …

2026-09-03 08:06, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Adjacent*
([Product](product.md)); here it means routers query the way apps do.

> add the part about routers, we need to keep the app router stuff, the outbox router stuff

2026-09-03 08:22, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> we DO want nostr concepts … -- we want to favour that vocabulary, we want to avoid current-fava bullshit vocabulary (e.g. "receipts")

2026-09-03 08:44, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. An agent asked whether
to put the user's words "outbox", "app relays" and "hints" back into a product document, since outbox
is a Nostr concept; the user agreed.

> outbox router needs indexer relays too on the ::new() …

2026-09-03 08:50, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

### fava2 sessions

> we need to expand a new path for … on the concept of routers: outbox router, relay hint router, app relay router.
>
> outbox router receives indexer relays to be used
> app relay routers accepts relays that are always used (i.e. always included by default)
>
> routing is always skipped if the read/write is done with an explicit list of relays

2026-09-03 20:47, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. The last line is changed on
2026-09-17 (below): explicit relays turn routing off by default, and routing can be turned back on.

> … Once we go online the publishing continues. Which might include all kinds of things like retrieving the p-tagged pubkey kind:10002 to get their list of relays (but this kind:10002 is just triggered by the outbox relay, not that publishing does anything to get it), connecting to the relay to publish it, handling relay authentication via the app policy if that's necessary, or handling connectivity failures with the destination relay, etc, etc. Again, all these things are not determined by the publishing code, they just might be triggered in their different local points that end up producing these types of effects.

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (publications):
the outbox router, not publishing, fetches a recipient's relay list.

> my list of router list was not exhaustive; it was just an example

2026-09-03 20:57, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. An agent said a fallback router
is valid only if the three routers named at 20:47 were not an exhaustive list. This extends the
20:47 list.

> not sure if it's captured, but routing results can come at different stages
>
> for example I might publish an event p-tagging 3 pubkeys
>
> app-relay router says "publish it to r1"
> outbox relay says "publish it to the author's relay r2"
> outbox relay subscribes to the 3 pubkeys' 10002, but the app is offline, so we only find the cached 10002 of the first one, outbox says "publish to r3"
> all this happens basically immediately since its all reading from local sources, a queue to publish the event in r{1,2,3} is preserved.
> the app goes online, but the indexer relay is unreachable, but publushing to known r1,r2,r3 go through.
> when the indexer relay becomes reachavble later the subscription for the missing 2 pubkeys complete (i.e. EOSE on the indexer relays) and we receive the 10002 of the second pubkey, the third pubkey doesn't have a 10002 in this indexer relay.
> the event is published to the new known relay.

2026-09-03 21:31, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> … I think this is wrong and I actually think giving some special thing to routers is strictly worse -- Subscription will be a public interface so if it changes applications will also need to change, so if we break it for external consumers we can also break it for Router.
>
> the one thing I didn't see spelled out is that any subscribers, and routers benefit from it, need to know when a relay sent EOSE so can know "there's no 10002 for pubkey 1" …

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`. A reviewer had worried that
routers receiving a complete subscription state get access to every field fava-subscriptions adds.

> … * routing is always automatic *unless* the app specifies relays explicitly: fava.publish(builder.with_relays([relay1, relay2])) or fava.subscribe(Query(\<filter>....).with_relays([relay1, relay2]))
> * separating "ReadRelay" and "WriteRelay" as a type is kinda strange; doesn't the context tell us if we're reading or writing already? why separate it? …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The first line is changed on
2026-09-17 (below). The spelling is the user's pseudocode.

> … designing a great DSL that explores all corner cases of the full breath of the high level things that Fava needs to provide to apps, from local first, to dynamic routing, …
> …
> let fava = Fava::new(......)
> .routers([
> Router::AppRelay.new({ relays: [ 'wss://relay1.com' ] })
> ]) …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The code is the user's
illustration of an exploration document, not settled syntax.

> … 2. I think I prefer .routers([ router1, router2... ]).stores({ event_cache: ...., unpublished_queue: .... })
>
> 3. I don't know if it's idiomatic to organize crates this way, but wouldn't it be nicer to have crates/routers/outbox/ which defines Fava::Routers::Outbox.new(), for example? …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Notes on an agent's API
exploration.

> 1. `outbox` doesn't work because it conflicts with the outbox router. Outbox is a well-known term in nostr. How about "PublishQueue"?
> …
> scoped({ with_cache: true, with_relays: LastChecked(3600), relays: [1,2], exclusively: true }).query({ kinds:[0], authors:[pubkey1]) -> "load from cache, but only from events that we know came from relay 1 or 2, and actually hit relays from that list if we haven't checked them for this in the past hour" …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Item 1 answers an agent that
had named the publication store "outbox". The `LastChecked` example is an idea; changed on
2026-09-12 (below), and again on 2026-10-28 ([fava-subscriptions](subscriptions.md#reusing-recent-relay-checks)).

> The one problem I do see is that keeping the combination of relay plus effective filter, even disregarding the authentication conditions, plus EOSE time, might get pretty hairy from memory pressure point of view. Not sure how to think about it. Perhaps queries should opt in to having this kind of thing tracked or perhaps we only actual track it when the last time checked is part of the scopes query. Because I imagine, for example, the outbox router will need to do this in order to avoid acquiring for the kind 10,002 all the time, particularly for people who do not have a 10,002 event.

2026-09-07 09:21, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 1. I dont like the term "freshness", any better naming? give me some proposals showing how they would look like used in the code.
> 2. for the memory budget, yes, that sounds good -- we should probably use an actual lru crate instead of implementing our own?

2026-09-07 09:26, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent proposed keeping the
memory of recent relay checks across query closures within a memory budget, for apps and the outbox
router alike; the user agreed to the budget. Changed on 2026-09-12 (below). The outbox router's map
is an `lru` crate cache (A14).

> … 2. yes, we don't say "its done publishing" until we have a finished result from the routers, for example, in the case of outbox router it would be once we have an EOSE for the 10002 of the people we wanted to deliver to …

2026-09-07 10:32, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent recommended that a
single discovered relay not finish a routed publication early; the user agreed. Open on master
([Requested, not met by master](#requested-not-met-by-master)).

> … a query for kinds:[0],authors:[alice,bob] arrives
>
> the query is routed/fragmented (i.e. kinds:[0],authors:[alice] goes to relay1, and bob's goes to relay2.
>
> as routes show up coming from the routing engines they are delivered to the thing that reconciles subscriptions at the relay level says "we have a new demand for kinds:[0],authors:[alice] on this relay"
> …
> I'm speaking in very course, directionally correct ways, what I'm saying is not to be taken literally, it's just how very very high level it should work. …

2026-09-09 12:30, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent*
([fava-relay and fava-relay-pools](relays.md), [fava-subscriptions](subscriptions.md)).

> … routes are streamed in.
>
> we might start with 0 routes for alice and bob, when a hit comes in for a pubkey, we consider that result in the query.
>
> for example for this example we start with 0, outbox router has never looked at the 10002 of them. It REQs for their 10002 and, when it EOSEs we only receive a 10002 for alice. We don't have a relay for bob. The fallback router can be hooked in some way so that it can now when other routers have ran. Perhaps the simplest solution would be to mark the fallback router in some way like .routers([Outbox, RelayHint,...], FallbackRouter) ? or perhaps the app could compose the routers fava ships in some way and have some simple DSL to assemble them so that the routers ran in some pipelien fashion or sometihng? or to keep things simpler we could just have .routers([....], fallbackRelays: ['wss://relay1.']) …

2026-09-09 19:37, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Answering an agent's question
on partial routing. The fallback shapes are ideas; changed on 2026-09-10 10:18 and 10:50 (below):
fallback is the last router.

> … also, if a fallback relay is used because the outbox router replies with EOSE and we dont have a 10002 for an author, and we REQ from the fallback, and later on the author DOES publish a 10002 and we receive it because the outbox's router 10002 was still subscribed, we DO NOT need to close the fallback relay's REQ, we just open a new REQ for the relay we want, but no need to remove the one from the fallback relay; once the observed query is no longer needed it just gets cleaned as normal.

2026-09-09 20:00, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

> … * routers might say use r1,r2,r3 for alice, use r3,r4 for bob -- the resolution of the routers might be separated by different times, might be 1ms, might be many seconds
> * whatever routing is expressed, can cause the establishing of a connection to some relays
> * caches backfills of data are irrespective of the routing and ocurrs independently of routing, i.e. if we had some kind 0 of alice the app gets it.
> …
> the way I imagine this would be some crate says "the app needs to execute the query kind 0 for alice,bob", then the routiung happens, as results from the router stream in with "for bob use relays ...." for "alice use relays .." some relays are choosen (i.e. we dont just send the REQ to ALL alice's relays and to ALL bob's relays, we choose a few of them), that causes a specific demand for kinds:[0],authors:[alice] on the choosen relays and a specific demand for kinds:[0],authors:[bob] on the choosen relays. (i.e. one demand on r1, another demand on r2, etc, etc) …

2026-09-09 20:33, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. The rest of the message
(grouping compatible filters per relay) is quoted in [fava-relay and fava-relay-pools](relays.md).

> … why can't fava.publish() simply call onto fava-publications crate
>
> then fava-publications says
>
> fava.route(event) -> this returns something like a thing that emits results as they are signaled by the routing engine
> …
> This is just a gross/coarse example, not to be taken literally. …

2026-09-10 08:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent*
([fava-publications](publications.md)).

> … 2. I don't fully understand the routing note you made. With your proposal, how is fava-routing not "pure calculations only" anyway? it sounds to me like it would still receive something like "send me routes to publish this event" or "send me routes to satisfy this filter" (which would include fragmenting the filter [alice,bob]'s kind:0 to "REQ bob's kind:0 in relay1 and alice's on relay2" …

2026-09-10 08:35, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Note 2 on an agent's
redesign that the user otherwise accepted ("Yes!").

> what I imagine is, roughly:
>
> fava.publish(....) -> fava_publications -> asks to receive routes on where to publish the event -> the router engine crate starts executing, ONE of the routers *MIGHT* (up to the app developer to choose which routers are used) use fava-router-outbox. This is a normal crate that DOES have access to ANYTHING an app uses, the event cache, ability to create subscriptions and execute them, receive info back, etc, etc. fava-router-outbox signals "I found a new route", the routing engine or whatever is called (if necessary, myabe fava-router-outbox just does something like routerInstance.new_route(\<route details>) and fava_publications adds that route to the list of relays where things are demanded to be published.
>
> Am I wrong? Maybe my very rought understanding of how rust works and all this shit is too "typescript" thinking?

2026-09-10 09:17, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> to be clear, publications doesn't name ANY router, it just says that it needs routes for the event, it doesn't know, but there could be 3 or 5 or 1 routers sending it results. publications knows NOTHING about whether there is 1 router or 5, whther there are fallbacks or not. it's completely irrelevant to it.

2026-09-10 09:20, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent had listed
what letting routers run their own subscriptions would cost.

> send a opus subagent to fix that hardcoded router types; the router should just declare the reason, which we should be
> able to compile in/out (i.e. we might enable for debugging, and remove otherwise).
>
> for example the outbox router might send, when it sends "publish x to relay1" something like source: "outbox" (i.e. the
> name of the router), reason: "pubkey x tagged"

2026-09-10 09:29, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`. An agent had found that
fava-publications stored why each relay was chosen as a fixed list of router kinds. Narrowed by the two
entries below.

> 1. does this need a `Reason` type? can't it just be a string?
> 2. why that _legacy thing? I don't want any legacy bullshit
> 3. does it really need a RouterId? I thought this would a little thing, not something so complex, can't we keep this a lot more simple?

2026-09-10 09:40, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`. Answering an agent's
proposal of a `Reason` type, a legacy decoder for stored reasons, and a `RouterId`.

> ok, that's obviously wrong and bad -- there should be no difference AT ALL there.
>
> what if, routers have a sync method and an async method, like the router code does:
>
> Fava::Builder.routers([ router1, router2, router3, router4 ])
>
> let allRoutes = []; for router in routers; do let routes = router.get_routes(allRoutes); allRoutes << routes; done
>
> fallback wouldn't be a special case, it would just be the last router in the array.
>
> so getRoutes or whatever is called returns, synchronously, all the routes it knows of without having to do any external checks, for example maybe the outbox router keeps an LRU where it knows "bob: { read: [relay1], write: [relay2] }" so it can immediately return a usable result for bob, for alice it doesn't know so it needs to start a REQ on the indexers. Maybe the user is offline so the indexer check will just sit there until the indexer relay reports that it's connected, etc, and then it says "ah, we have a new relay for bob and here are the relays for alice" and it signals those additions.
>
> something like that?

2026-09-10 10:18, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent had said reads
already used a stricter rule than publications. The ordered, synchronous routers are proposed as a
question ("something like that?"); together with the 10:50 note below, this changes the 2026-09-09
19:37 fallback ideas: fallback is the last router in the list.

> … * router names shouldn't be hardcoded anywhere
> * no special forks should exist based on which router is active/inactive or providing results
> * ideally we would be able to have a very /simplify way of building in a way that allows us to see "this query had this part of its filter executed in this relay because router X said the following", or "we published this event because router X said that ....." -- no need to persist that information beyond runtime. ------ this stuff is very cherry-on-top and shouldn't add much complexity or code at all …

2026-09-10 10:31, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`. The user's own summary
of what had been settled on router reasons. The runtime view is not built (A10).

> I wanted that installing routers should be done at fava construction, no "install_routers" thing just like Fava::new().routers([ router1, outbox, whatever ]) …

2026-09-10 10:49, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`.

> add as a note: "Fallback" is not a special exception; it's just he last router.

2026-09-10 10:50, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`.

> note: there's a "for reads the engine takes at most ..." -- no difference between read/write -- both need to exercise the same router-specific criteria on what routes are returned.
>
> for example outbox router will see, for example, that we want to REQ with 10 authors, it will try to load the 10002 of those 10 authors; maybe it gets 5 right out of its LRU so it immediately knows
>
> alice: r1,r2
> bob: r1,r3,r4,r5,r6....,r10
> carol: r1,r5
> damon: r5, r9
> sussie: r2, r9, r7
>
> from the intersections it calculates the most efficient way of choosing what queries to send where, ideally having two relays per pubkey, it might do something like (my calculation might be off)
>
> alice: r1,r2
> bob: r1,r2
> carol: r1, r5
> damon: r5, r9
> sussie: r2, r9
>
> for bob we could have picked r10, and r9, for example; but damon already forces us to choose r5, and r10 would only get us coverage for bob, but we already have r1 in the mix.
>
> the algorithm will evolve, for example, not now, but in the future, we'll want to favor relays we are already connected to, or that have some kind of high score for some reason (i.e. maybe they serve us events faster, or they give us events other relays typically don't give us, or it has more generous limits, etc) -- this will be flexible. but other routers that are more deterministic (like app relay router) don't need any of this; this logic/algorithms/design are a router-specific thing. Maybe someone builds a different outbox router and they use their own that has a totally different algorithm than this one.

2026-09-10 11:01, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. On a draft that capped relays
for reads in the engine. `OutboxRouter` applies the two-relay rule to reads and to a publication's recipients (A13).

> routers should receive, as-is, whatever they need to route, the filter as is, the event as is, etc, etc.
>
> it just might be, for example, that relays expose something like relay1.active_subscriptions() which allows outbox router to check "oh, there's an active subscription for this exact thing already in relay1, I'll choose that one" or "oh, relay1 it's at capacity, no new subscriptions can be created there so I wont even consider that one"
> …
> I don't know, just spitballing here

2026-09-10 11:10, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. The first paragraph is a
direction; relay scoring is an idea, deferred at 11:26.

> can't the routers just call fava.subscribe.... as normal? like I don't get why they can't access everything an app would be able to access

2026-09-10 11:22, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. An agent had proposed that fava
supply routers' dependencies at construction through a routing-specific arrangement. Clarified on
2026-12-03 09:50 and 10:06 (below): routers never route through other routers and reuse the
underlying machinery through `RouterContext` in `fava` (A39).

> route only grows, yes, that's fine.
>
> ranking relays, something for the future, to keep track of, not to do now at all, just something to consider so our design doesn't completely shut off that possibility
>
> outbox could keep a use_cache true, use_relay false for kinds:[10002] -> that way any new 10002 that comes in for whatever reason matches it and it updates its LRU

2026-09-10 11:26, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent's
open questions on the ordered-routers draft, which noted that a relay can never be dropped from a
route and asked how the outbox router's LRU stays fresh.

> LRU 1000 entries
>
> is the attach necessary? if I'm asking for something that demands complexity somewhere else or something like that dont just blindly make things happen, maybe I ask for some sugary DSL that adds a ton of compleixty somewhere else, if I don't know about the tradeoff then I can't assess whether things are worth the trouble.
>
> > Warm start timing: does a cache lookup have its first result ready as soon as it's created?
>
> whatever, I don't care. whatever is easier or right. …

2026-09-10 11:45, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent's
open questions, among them the LRU's size and a new `Router::attach` for a lookup handle. The map
holds 1,000 entries (A14). The warm-start timing was left to the agent.

> … I want to understand the first cost more, because I absolutely dont want that bullshit lookup thing. but why is it needed? I still dont understand, why can't any router just do fava.subscribe() or call whatever fucking bullshit it wants

2026-09-10 11:57, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. After pasting an agent's cost
table whose first row added a `Lookups` trait so routers could query without fava-subscriptions.
Clarified on 2026-12-03 09:50 and 10:06 (below): routers reuse `fava-events`, `fava-observations`,
`fava-relay-pools`, and unrouted `fava-subscriptions` / `SubscribeBuilder` through `RouterContext`
with no parallel lookup trait (A39).

> "Cost of the watch. When a new relay list arrives, Outbox re-parses only lists newer than the entry it holds. No extra indexing; revisit only if profiling says so."
>
> this should be a VERY normal process for ANY subscription; if there's any boilerplate bullshit or any work outbox router has to do just to say "this new event came in on this observation", then we need to fix that on the subscription side, not add fucking bullshit boilerplate in outbox and in ANY OTHER FUCKING THING THAT CONSUMES FUCKIGN EVENTS!
>
>
> I haven't read the items in the table, but the first one already has my hair on fire... "worth it"? are you insane??!?!?! adding some bullshit Lookup method and trait and fucking shit???? NO! that's absolutely insane! we CANNOT do that -- there must be a cleaner solution, but adding that or any kind of artifact code to make a router (or ANY fava crate) need to do ANYTHING special to call onto ANY part of fava is an absolute disaster and we need a better approach.

2026-09-10 11:59, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The first line is the
agent's text the user quoted. At 12:11 (below) the user set it aside for the routing work only; it was not withdrawn.

> ok, whatever, we'll revisit this shit somewhere else; just keep this out of the pad and have the stupid outbox router do the stupid recomputation internally; I will take how subscriptions actually work somewhere else in a different session

2026-09-10 12:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent had offered a
channel-shaped change feed on subscriptions for the outbox router. An interim for the routing work
then being written: the outbox router does its own recomputation. The user took up how subscriptions
work that evening ([fava-subscriptions](subscriptions.md)); the 11:59 demand stands.

> 1. `people` is retarded. this are not poeple, these are pubkeys, you fucking moron. routing entries could have like a "covers" that can be set to a bunch of pubkeys or to empty (which means it doesn't cover anyone specific), for example app relay routers could say "this query you asked for, this relay x doesnt cover anyone specific but its to be included anyway".

2026-09-10 12:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent's draft put
a `people` field on each routing entry so the fallback router could see who is covered.

> that sounds good, /opsx:propose

2026-09-10 21:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent asked the user
to confirm three things, among them that a changed request gets a fresh route and REQs it no longer
needs are closed; the user agreed. *Adjacent* ([fava-subscriptions](subscriptions.md)).

> … Reusing recent relay checks:
>
> KISS. No support for it at the primitive level. Only outbox router locally supports this in some in-memory state it tracks so it’s not constantly asking for 10002 of people. KISS. We might revisit this decision later but for now just build it in the outbox router. …

2026-09-12 09:19, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent's
question about reusing recent relay checks. This changes the 2026-08-23, 2026-08-24 and 2026-09-07 ideas of a
query- or scope-level "checked in the past x time": only the outbox router remembers, in memory.
Changed on 2026-10-28 and 2026-10-29: a subscription can accept a recent relay check
([fava-subscriptions](subscriptions.md#reusing-recent-relay-checks)); the outbox router keeps its
own map (A14, A30).

> to be clear, outbox lookup memory should be an LRU map of pubkey<>relays, where a pubkey that EOSEs with no result gets an empty array or something like that indicating the known empty value -- ie. we don't just record the "we know there's nothing for this pubkey", we record all results so we don't need to constantly retrieve 10002, not even from the cache, when we've already loaded a result for that pubkey.

2026-09-13 21:13, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> why would fava-router-* talk to fava-events instead of using fava.subscribe(.... like any other caller???

2026-09-14 16:26, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> like, fucking outbox and routers DO NOT FUCKING TALK TO THE FAVA-EVENTS DIRECTLY, THEY FUCKING USE FAVA.SUBSCRIBE .... CANT YOU USE AT LEAST FUCKING DO THAT??!??!!

2026-09-14 18:37, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. An agent's plan kept
routers calling `fava.events()`.

> why can't the routers get fava? just change how its fucking built if its necessary....

2026-09-14 18:50, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Together with the
16:26 and 18:37 messages above, clarified on 2026-12-03 09:50 and 10:06 (below): routers should
never invoke other routes and instead reuse the existing underlying machinery (`fava-events`,
`fava-observations`, `fava-relay-pools`, unrouted `fava-subscriptions` / `SubscribeBuilder`) via
`RouterContext` in a strict bottom-up runtime DAG (A39).

> … if fava-subscriptions were architected properly with the fucking resource demand thing it would say something like "I need to execute this filter -- what relays do I need?"
>
> and the answer should STREAM such that the subscription thing should discover relays with the appropriate filter such that the subscription starts sending the relay.req(\<rewritten-filter-for-this-relay>) …

2026-09-14 19:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent*
([fava-subscriptions](subscriptions.md)).

> fava-subscriptions should also not have any network machinery; it only places a demand to receive routing, as routes come in with the per-route filter, they are placed as demands on each relay. …

2026-09-15 10:54, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. *Adjacent*
([fava-subscriptions](subscriptions.md)).

> … sources.relays = from what relays to add a demand/publish to
> sources.cache = query the cache?
> sources.routing = use the router to add relays? (equivalent to what we've called in the past "auto" routing vs "explicit" routing)
>
> when setting relays or exclusive_relays routing defaults to false
> …
> fava.scoped({ account: bob, sources: { relays: [relay1] } }.publish(...) -> publish as bob in relay1
> fava.scoped({ account: bob, sources: { relays: [relay1], routing: true } }.publish(...) -> publish as bob in relay1 and in whatever else the routers say to publish to
> fava.scoped({ account: bob }.publish(...) -> publish as bob in whatever the router say to publish to …

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. This changes 2026-09-03
20:47 ("routing is always skipped" with explicit relays) and 2026-09-06 21:17: explicit relays turn
routing off by default, and an app can turn it on beside them. The full scope design is in
[fava-scope](scope.md).

> for item 02, any mix of exclusive relays and demand for routing should simply faily at the scoped() call level -- any invalid combination should immediately fail: …

2026-09-17 15:25, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. *Adjacent*
([fava-scope](scope.md)).

> publish with relays=false or empty on_relays and routing false should immediately error out for publication -- i.e. there's no point in saying .publish() when we have guarantee that the publication will never be sent anywhere -- there is "local-only" publication

2026-09-18 14:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. *Adjacent*
([fava-publications](publications.md)): a publication needs explicit relays or routing.

> … why? why would individual events have any type of routing exception? that should be completely irrelevant -- dig deep on this

2026-09-24 08:05, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`. Answering an audit line
that said replies and reactions are not routed to the author's read relay, and that a stranger's
relay list can point routing at local addresses.

> * I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space -- update pad
>
> * yes, the filter gap on outbox is real and should be addressed; send sonnet agents to review how welshman/ndk/applesauce do this; three sonnet subagents should produce an explanation with references to where this logic is, then another sonnet subagent should re-review to ensure they got the analysis right, then an opus subagent (single opus for all three repos) should receive the investigations with from those subagents including references and should double check that it works in that way and propose the right /cohesive /karpathy-guidelines /simplify design to do this properly. -- use a workflow for this part

2026-09-24 08:17, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`. An agent recommended
dropping a queued filter of local relay URLs and keeping "tagged-read routing" (the outbox router
routes reads only by their `authors`) parked until an app needs notifications. The first line
changes the 2026-07-12 and 2026-08-12 local-address and provenance entries: routing does not filter local
addresses for now. The second rejects parking the tagged-read gap (A21); the research procedure is
a one-off instruction.

> 5. yes, that sounds like it should be completely simplified

2026-10-01 08:47, Codex session `01a0f28b-b64c-79b0-99bd-da5d5317a8bd`.
Answer to removing the publication-specific routing description that copies the retained event,
and the separately stored author that duplicates its author. Existing event information goes
through one routing contract; the answer selects no new routing behavior or request type.

> send a subagent to do it and land it and tell me which one is next

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
Authorization to implement and land the publication-to-router simplification above (A6).

> let's stay focused on the subscription/outbox thing but track the '**where should generic event-replacement rules live**' questions wherever we're tracking all these things so we don't lose sight of it

> yes, outbox router shouldn't be doing that check; wherever that check belongs, it definitely doesn't belong in a consumer, and outbox router is just consuming that data

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
The user rejected fava-router-outbox's extra winner selection. The owner of generic event-replacement rules
remains open in [Boundaries](boundaries.md) A9.

> routers might sometimes be able to tell immediately the routing, sometimes with a lot of latency; results need to be able to be provided as they arrive without waiting for one set completion -- both for read/writes
>
> for example, if I publish an event p-tagging alice and bob it would need to be published to a subset of my write relays and alice and bob's read relays, maybe the outbox router has in an in-memory LRU my own write relays, so it can tell that immediately. alice's relay list is not in memory but it's in the cache, so when it queries fava-subscriptions for kinds:[10002], authors:[alice,bob] the 10002 of alice comes immediately served from the cache, so it coems quickly. Bob we don't have so maybe it needs to REQ on the outbox-configured relays, so it will be far slower than the other two.
>
> Just because receiving the 10002 of bob is slow doesn't mean we need to hold up the publishing to my write relays or the selected alice's read relays

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
Both reads and writes use destinations as they are found, without waiting for discovery to
finish. The LRU/cache/network arrangement and relay subset are illustrative, not new cache
mechanisms or a change to relay-selection policy (A4, A7, A27).

> do it.

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
Authorization to return destinations and discovery completion from one router observation,
removing the separate completion read and fava-router-outbox's stored completion flag. The incremental
read/write requirement above remains; the answer does not authorize a wider routing framework
(A4, A27).

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent ([fava-scope](scope.md)): explicit relay work is additive unless an exclusive set is supplied;
exclusive work consults no routers. fava-scope owns selection and read admission projections.

> I think my idea was to have it publish/req to relays following relay hints of an event we are tagging or loading stuff from. for example REQ "#e":[<some-id>] would mean: 1. load event some-id from the event-store; if not found: no route added by hints router 2. if some-id event is found in the event-store: return route hints of the relays where we've seen that event coming from. if we receive on the router a "publish event x" and the event payload has a [ "e", <event-id>, <marker>, <route-hint> ] the router returns <route-hint> as a target of where we should publish the event.

> keep the original lookup; this router is very simple and should add no annoyance

2026-10-09, current Codex conversation; exact UTC time and session attribution unavailable.
The tag array illustrates the desired target, not a new wire encoding: NIP-10 places the relay
hint at index 2 and marker at index 3. The lookup result is retained for that route (A12).

> 5. configurable, but we default to all author's write relays. the outbox router should take somethine like an optional author_max_write_relays: x. When set we choose that number of relays from the author's write relay candidates. Ideally (but we dont need to do this now if its not easy, we can just record that we want to do it at some point), it will choose from the write relays that we are connected to already.

2026-10-14, current Codex conversation; exact UTC time and session attribution unavailable. The
default and optional author write-relay maximum are settled. The connected-candidate preference is
deferred: no existing passive connected-relay view is available to fava-router-outbox (A13, A24).

### Runtime router relays

> why not simply make it outbox.add(<relay>) so the repl could create the fava instance with the
> routers installed and empty, so I could add them like that?

2026-10-28, via the coordinating session; exact session and UTC message time unavailable. Said
after sketching `/config relays indexer add ...` and `/config relays fallback add ...` commands
for the e2e REPL ([e2e-apps](e2e-apps.md) Requested). Answered by A29.

### Runtime app relays

> can't we just add to AppRelays something like ... app_relays.relays() // read relays /
> app_relays.add_relay("wss://....") // adds a relay / app_relays.remove_relay("....") // removes
> one relay / app_relays.set_relays(relay_list) // replaces the relay list. I don't care about how
> this behaves; i.e. if it takes effect retroactively ... ideally it does affect existing
> subscriptions; at least add_relay() would, removing relays from existing subscriptions I don't
> know if it's supported. But if retroactively affecting is complex in any way, then it doesnt
> matter

> but then the app needs to keep track of the app relays router? can't fava just give it the
> handle in some way?

2026-11-03, via the coordinating session; exact session and UTC message time unavailable. An agent
proposed `relays`, `add`, `remove` and `set` and `Fava::router::<R>()`; the user approved: "looks
good -- implement, document, update readme(s) accordingly". He then asked:

> the other routers should allow for runtime configuration too; do they?

Amends A11 (`AppRouter` was "fixed for its lifetime"); answered by A31.

### Router crate paths and type names

> I wish the crates would be on crates/routers/{app,outbox,fallback} tbh and the name to be
> fava::routers::{Outbox,App,Fallback}Router

and then:

> let's park that idea, for now let's just do crates/routers/<router> and fava::<router>Router

2026-11-03, via the coordinating session; exact session and UTC message time unavailable. The
coordinating session then told him that `fava-router-outbox` depends on `fava`
(`OutboxRouter::new(&fava)`), so `fava::OutboxRouter` would be a dependency cycle, and asked how
to handle it. He chose option (b), no re-export from `fava` for now, with the single answer:

> b

Answered by A32.

### REPL router flags

> let's make the repl have $<router>_router predefined for the routers installed. fava-repl
> --routers app,outbox would install and define $app_router and $outbox_router or fava-repl
> --app-router-relay relay1 --app-router-relay relay2 would install and define $app_router and
> configure it with relay1,relay2 -- same command with --routers outbox would do exactly the same
> but also install and define $outbox_router -- for example: fava-repl --routers fallback
> --outbox-router-relay relay1 would install and define $outbox_router and configure it with
> relay1 and install and define $fallback_router with [] later I could do
> $fallback_router.add('relay2')

2026-11-03, via the coordinating session; exact session and UTC message time unavailable. Answered
by A33.

### Type rename

An agent proposed renaming five owner types the way `Events` became `FavaEvents`, among them
`Routing` → `FavaRouting`. The user agreed:

> fix them via subagents

2026-10-21, current Codex conversation; exact session and time unavailable. The Rust type
`fava_routing::Routing` is now `fava_routing::FavaRouting`. This renames the type only; behavior
is unchanged.

### Publication `p`-tag limit and list exclusion

> when there are many p-tags in an event it shouldn't be delivered to their p-tagged recipients; and kind:3 nor any kind of list (10xxx) should either regardless of the number of p-tags. For non-list we should have a limit of maybe 5 p-tags -- if >= 5 p-tags we dont route to the p-tagged people.

2026-12-03 09:08, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`. Changes the 2026-07-11
07:27 statement above: keeps excluding `kind:3` and list events regardless of `p`-tag count, and
lowers the non-list threshold from more than 10 to 5 or more (`>= 5`, allowing at most 4).
Answered by A36–A38.

### Router access to underlying machinery without routing

> yeah, I think routers shouldnt need to ever use other routes; what I wanted was for routers to not need to reimplement access to cache, live subscriptions, talking to relays; all the underlying machinery that comes from fava-events,observations,subscriptions,cache etc etc

2026-12-03 09:50, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`. Clarifies the
2026-09-10 (11:22, 11:57) and 2026-09-14 (16:26, 18:37, 18:50) statements above: routers never need
to invoke other routes, and instead reuse the existing `fava-events`, `fava-observations`,
`fava-subscriptions`, `fava-relay-pools`, and cache machinery without reimplementing it.

- At 10:06 UTC in the same session, an agent presented options to break the `Fava`–router ownership
  cycle; the user selected Option B: keep `RouterContext` and `PreparedRouter` in `fava` (zero new
  crates) with a strict bottom-up runtime DAG instead of `WeakFava`. Answered by A39 and
  [fava](fava.md) A58.

## Assumptions

- A1. The engine is `fava-routing`; the built-in routers are one crate each: `fava-router-app`
  (`AppRouter`), `fava-router-hints` (`RelayHints`), `fava-router-outbox` (`OutboxRouter`) and
  `fava-router-fallback` (`FallbackRouter`). The user named the routers and asked for outbox naming; the
  crate and type names are agent choices.
- A2. **Superseded by A34 (2026-11-04).** An app listed its routers after `Fava::new(..)`, through
  `fava.routing().install(Routers::new().with(..))`. `Fava::new` now takes the prepared routers
  and installs them. A router that needs fava is still built from the ordinary `Fava` handle.
  `FavaRouting::install` is the owner's call, made once by `Fava::new`; it panics when routers
  are already installed.
- A3. A `Fava` built with an empty router list routes nothing. Under A39 and [fava](fava.md) A58,
  `FavaBuilder::build` constructs routers via `&RouterContext` (whose `subscribe` is unrouted)
  before creating and installing `FavaRouting`, so no `Fava`-assembled router can open a route
  before install. Direct callers of `FavaRouting::new` still keep its uninstalled state: a route
  opened before `install` stays empty until `install`, then fills like any other. Restored
  publications start delivery after install, so theirs is never opened early.
- A4. The router contract is two traits. `Router::open(&RouteRequest) -> Box<dyn RouterWork>` starts
  one request's work and may start lookups. `RouterWork::routes(earlier)` returns
  `RouterObservation { destinations, finished }`, derived from one state read and from memory
  only, given what earlier routers picked in the pass. There is no separate completion method.
  `RouterWork::changes()` returns `Some(Changes)` to
  ask for another pass, or `None` if the answer never changes. An answer gives destinations usable now; it is repeated as discoveries arrive,
  rather than withheld until the final destination set is known.
- A5. A pick is `Destination { relay, filters, covers }`: for reads, the filters to send on that
  relay; `covers`, the pubkeys it serves (authors or `#p`-tagged pubkeys for reads, the author or
  `p`-tagged recipients for publications). A destination with empty `covers` is still included.
- A6. A read request, `RouteRequest::read(filters)`, carries every filter unsplit. Event
  references were removed on 2026-10-26: every caller passed none and no router read them
  ([fava-primitives](primitives.md) A15). A publication request carries the retained `Event` as a shared, fixed route-opening snapshot,
  including before signing; its recipients come from `recipients(&Event)` (A36–A38). Later signing does not replace
  that snapshot or reopen routing. There is no second publication-specific description; the
  `Arc<Event>` representation is a design choice, not a new user requirement (2026-10-01).
- A7. The engine runs one pass when a route opens and one each time a router's `changes()` fires.
  Router calls run outside the engine's locks; a pass overtaken by a newer one is discarded. Picks
  are added per relay (relay → filters); nothing is removed while the route is held; a pass that
  adds anything bumps the route's revision. The engine has no relay cap, no request splitting, no
  fallback role and no read/write difference.
  Each pass exposes the destinations found so far even while some router or pubkey is still
  waiting. Read demands and publication sends use those destinations without a routing-completion
  barrier; later discoveries add work without delaying earlier work.
- A8. `FavaRouting::route(RouteRequest)` returns a retained `Route`; dropping its last handle drops every
  router's work for it, which releases the lookups that work opened. `WeakRoute` refers to a route
  without retaining it.
- A9. Consumers see only `RouteState { revision, destinations, finished }`, each destination a
  `SelectedDestination { relay, filters }`: no router identity, count, order, coverage or reason.
- A10. No reason for a pick is recorded, stored or shown. The user asked, hedged, for a runtime-only
  "this relay because router X said …" view, cheap and not persisted (2026-09-10 10:31); none
  exists ([Requested, not met by master](#requested-not-met-by-master)).
- A11. `AppRouter` puts its relays in every routed read, with all its filters, and every routed
  publication. It covers no one. Its relay list changes at run time (A31).
  2026-11-02, the user: "there should be no "app-wide" relay defaults; that's the job of routers,
  particularly of app router that always returns the configured relays as the router to be used"
  ([fava-scope](scope.md) A28). This makes `AppRouter` the home of an app's configured relays. Its
  crate, `fava-router-app`, existed until the 2026-10-13 rewrite that removed the earlier event
  consumers (commit `c11cde96`; 41 lines) and was not restored with the outbox and fallback
  routers. It came back on 2026-11-02 fixed at `AppRouter::new(relays)`; the user's 2026-11-03
  request (Requested, "Runtime app relays") amends that: the set is the starting list, and
  `add`, `remove` and `set` change it (A31). A route only grows (A7, the user's "route only grows,
  yes, that's fine", 2026-09-10), so a router cannot take a relay back from open routes.
- A12. `RelayHints` offers the relay hints in a publication's `e` and `a` tags (and `E` and `A`
  tags on `kind:1111`), and the confirmed relays where the event cache saw the events named by a
  read's `ids`, `#e`, `#q`, or `#E` values or a publication's `e` (and `kind:1111` `E`) tags. It
  takes no relays of its own: always-included relays are `AppRouter`. Under A39, `RelayHints::build()`
  takes no arguments and reads `FavaEvents` from `RouterContext::events()`, running one infallible
  `FavaEvents::query(&[FilterSnapshot::new().ids(ids)], None)` in `open` without a relay admission
  restriction (superseding the earlier separate `EventStore` argument). Its work retains that
  snapshot: later arrivals or scope changes do not change its destinations. It asks no relay and
  covers no one. This keeps the user's 2026-10-09 clarification (literal one-shot lookup, pending
  publications and read scope do not affect it) without adding a cache getter to `Fava`. Read
  `nevent` references were removed per A6.
- A13. `OutboxRouter` sends a read to its authors' write relays. A read filter with no `authors` and
  `#p` values goes instead to those pubkeys' read relays, with no other tag or `#e`/`#q` routing.
  `RelayList::parse` deduplicates `read` and `write` relay lists in first-seen order using
  normalized `RelayUrl` equality before any limit applies. Across all of a filter's pubkeys it
  repeatedly takes the relay serving the most pubkeys still short of two currently valid picked
  relays (counting only picked relays still present in that pubkey's current candidate list, so a
  live kind-10002 replacement on an open route adds newly declared relays while keeping earlier
  picks; ties go to the lowest URL), sends each relay the filter narrowed to the pubkeys it serves
  (`authors`, or the `#p` set, including when the filter carries a `limit`, preserving `limit`),
  populates `Destination.covers` with those served pubkeys for both `authors` and `#p` reads, and
  keeps earlier picks. For a
  publication the recipients' read relays go through the same picker, two per recipient shared
  across recipients, with earlier picks kept. The author's write candidates are all used by
  default. `OutboxRouter::set_author_max_write_relays` takes that many deduplicated publication
  candidates in the selected relay-list order, without ranking. For kinds 0, 3 and 10000-19999
  every indexer is added, covering no one. The user asked for intersections, ideally two relays per
  pubkey; the greedy order, the tie-break, narrowing limited filters while preserving `limit`, `#p`
  reads only when there are no authors, and populating `Destination.covers` for `#p` reads (updated
  2026-12-03 from earlier agent choices that left limited filters whole and `#p` `covers` empty) are
  agent choices. No design
  review by the three-library procedure of 2026-09-24 has run for the `#p` route; it is the
  review's candidate.
- A14. `OutboxRouter`'s map is an `lru` crate cache of 1,000 pubkeys; past that it evicts the
  entries least recently read by `routes` that have zero open routes pinning them and no live
  indexer lookup, and an evicted pubkey is looked up again by the next route that names it. Every
  open `OutboxWork` holds a drop guard (`RoutePins`) that increments each named pubkey's active
  route count on open and decrements it via `peek_mut` on drop without perturbing LRU recency, so
  cached entries whose earlier lookup dropped can never be evicted out from under a same-route or
  concurrent-route overflow. (Changed 2026-11-04 for same-route lookup pinning; hardened 2026-12-03
  with `RoutePins` active-route pinning so cached entries stay pinned even after their original
  lookup drops; `fava-subscriptions` opens the new route for a changed filter before it drops the
  old one, fava A45.) Eviction is the router's own state, so this fix is here, not in
  `fava-routing`.
- A15. `OutboxRouter` fills the map this way. For pubkeys with no entry it first starts per-pubkey
  relay-free scoped kind-10002 subscriptions (`.use_relays(false)`) outside the cache lock and
  drains their synchronous local cache backfill, then opens one shared fixed-relay `subscribe`
  (`.only_on_relays([indexer])`, also outside the cache lock) for kind 10002 by only the pubkeys
  that remain `State::Pending` after cache backfill, with no inherited on-relay admission. Already
  cached relay lists resolve synchronously with zero indexer `REQ`s. Later routes naming pending
  pubkeys join an active lookup (or start a fresh lookup if the prior lookup already concluded via
  `CLOSED`); the last route to drop a `Pending` entry with no remaining active routes or newer
  lookup pops the entry and aborts its held subscription. Every current indexer answering `EOSE`
  (with at least one indexer) records `State::NoList` for pubkeys still unfound; an indexer
  answering `CLOSED` concludes the active route once every current indexer has answered without
  persisting `State::NoList`, leaving the pubkeys `State::Pending` for a later route or newly added
  indexer to retry (removing a `CLOSED` indexer when every remaining indexer answered `EOSE`
  concludes `State::NoList`). The lookup tracks per-indexer `EOSE` vs `CLOSED` settlement and
  completion; it does not write selected lists. The relay-free scoped subscription for each tracked
  pubkey's kind 10002 keeps the map current from the event level's selected lists, replacing
  `NoList` or the prior list without ranking events again. Incremental removal of the current
  selected ID marks that entry `NoList` while retaining its held subscription, so a later addition
  can supply a replacement or reappearance without depending on multi-item atomic delivery.
  Capacity eviction ends the retained interest. This replaces the prior agent choice to drop the
  entry and observation on removal.
- A16. `OutboxRouter`'s cache-only and fixed-indexer consumers chain `.use_relays(false)` and
  `.only_on_relays([indexer])` on `ctx.subscribe(..)` via `RouterContext::subscribe` (A39, reusing
  `fava`'s `SubscribeBuilder` with routing disabled); there are no app defaults to hide stored or
  queued relay lists. They run as the logged-in session.
- A17. A router's own lookups are structurally unrouted: `RouterContext::subscribe` calls
  `FavaSubscriptions::subscribe_unrouted` with `routing: None` (A39, [fava-subscriptions](subscriptions.md)
  A51), so routers cannot invoke routing even if they omit `.only_on_relays(...)`.
- A18. `FallbackRouter` covers, on its relays, every pubkey no earlier destination covers for that
  specific filter (or for the publication): read authors (narrowing `authors` to remaining
  uncovered authors for that filter, preserving any `limit`), authorless reads with valid hex `#p`
  pubkeys (narrowing `#p` to remaining uncovered pubkeys for that filter and emitting
  `covers: remaining`, preserving any `limit`), and a publication's author and recipients
  (`recipients(&Event)`, A36–A38). An earlier destination covers a read filter's pubkey only when
  `destination.covers` contains the pubkey and one of `destination.filters` covers that filter's
  constraints (so covering Alice's notes never suppresses fallback for Alice's reactions or
  `#p`-mentions).
  It falls back to its exact-filter containment check (`!earlier.iter().any(|d| d.filters.contains(filter))`)
  only for authorless read filters with no valid `#p` pubkeys (updated 2026-12-20).
- A19. Router order is the app's policy and is not checked.
- A21. Reads that name pubkeys only in `#p` get outbox relays (A13); reads that name events in `#e`
  or `#q` get the relays where those events were seen (A12). The user said the gap is real and
  must be addressed (2026-09-24 08:17).
- A23. There is no route preview. Open: whether fava2 wants the "what will this compute to" preview
  the user asked of a NIP-17 crate (2026-07-28, NMP).
- A24. Ranking relays by live relay state is not built. The user would ideally prefer already
  connected author write candidates, but only when fava-router-outbox can consume an existing passive view;
  there is no such view here. No API, callback, or consumer wiring is added solely for that
  refinement. `RouterContext::pool()` already exposes `FavaRelayPools` passively (A39), so adding
  it later needs no new router contract.
- A25. Relays are not filtered by address: local and private relay URLs route like any other.
- A26. Only `RelayHints` sends a reply to relays where its parent was seen; `OutboxRouter` reads only `p`
  tags.
- A27. The observation's `finished` field says its destinations are everything
  the work will add. The engine combines destinations and completion from each returned
  observation in the same ordered pass. `RouteState::finished()` is true when every observation
  says so, and false until routers are installed; an installed empty
  router list is finished at once. This flag describes completion of discovery, not whether the
  current destinations can be used. A pass whose `finished` differs from the current state
  republishes the state with a new revision even when no destination changed. `AppRouter`,
  `FallbackRouter` and `RelayHints` return `finished: true`. `OutboxRouter` is finished when each
  pubkey of the request has a list, a recorded `NoList`, or a lookup held by that route that has
  concluded (every current indexer answered by `EOSE` or `CLOSED`; with no indexers the pubkey stays
  pending, A29); it decides this inside `routes`, under the lock that guards the map, so the
  destinations and completion come from that one read. An indexer that never sends EOSE or CLOSED
  keeps the route unfinished.
- A28. **fava-router-fallback restoration decision (2026-10-14).** `fava-router-fallback` owns the specified
  last-plugin behavior in A18. It is an ordinary `Router` and `RouterWork`: it receives earlier
  destinations only through `routes(earlier)`, owns no engine state, and adds no fallback branch,
  completion barrier, or privileged engine role.
- A29. **Routers get their relays at runtime (2026-10-28).** The user (Requested, "Runtime router
  relays"): "make it outbox.add(<relay>) so the repl could create the fava instance with the
  routers installed and empty". Decisions, the agent's:
  - `OutboxRouter::new(&fava)` and `FallbackRouter::new()` start empty; `add(relay)` is the one
    way to give either a relay. A constructor taking an initial set as well would be a second
    door for the same job, so `new` takes none. An app with fixed relays calls `add` after `new`.
    A34 supersedes this for the outbox router (its `build(indexers)` takes the starting indexers,
    as the user wrote) and keeps it for the fallback router (`FallbackRouter::build()`, then `add`).
  - Both are `Clone`; clones share one state. The app builds the router, installs a clone with
    `Routers::with`, and keeps its own handle. `Routers::with` takes the router by value, which
    is why the handle is a clone and not a borrow.
  - `relays()` returns a `Live<BTreeSet<RelayUrl>>` on both (`OutboxRouter`: its indexers). Each
    router already held its relays as a `fava_live::Value` shape (`OutboxRouter` publishes changes
    through one), so a `Live` is the smaller coherent choice than a snapshot method.
  - `add` of a new relay wakes every open route (`RouterWork::changes`), so routes grow (A7).
    `FallbackRouter` reads its current relays on each pass. `OutboxRouter` adds the indexer to kind-0/3/1xxxx
    publications and asks it, as one more fixed-relay lookup, for the relay lists of the authors
    each open lookup still has pending. An author already concluded `NoList` stays so.
  - With no indexers `OutboxRouter` does not conclude `NoList`: an unknown author stays pending, and
    its routes unfinished (A27), until an indexer is added and has answered. The conclusion
    needs every current indexer to have finished, so adding one while a lookup is in flight
    delays it.
  - `remove` and `set` came later (A31).
- A30. **Overlap with fava-subscriptions' recent relay checks (2026-10-29; follow-up, not part of
  that change).** Once a subscription can accept a recent relay check
  ([fava-subscriptions](subscriptions.md) A38–A43), the part of `OutboxRouter`'s map that records "kind
  10002 of this pubkey was looked up on the indexers" is a second memory of the same fact
  (`10002:pubkey` checked on each indexer). The follow-up folds that part in where it can:
  `OutboxRouter`'s lookup `subscribe` accepts a staleness, and the map keeps pubkey to relay list,
  which the user wants held so kind 10002 is not read again "not even from the cache"
  (2026-09-13 above).
- A31. **Runtime relays on every built-in router; `Fava::router::<R>()` (2026-11-03; built).** The
  user's Requested "Runtime app relays". Decisions, the agent's, approved by the user for
  `AppRouter` and extended by his question about the other routers:
  - `AppRouter`, `OutboxRouter` (indexers) and `FallbackRouter` have one shape: `relays() ->
    Live<BTreeSet<RelayUrl>>`, `add(relay)`, `remove(&relay)`, `set(relays)`. All are `Clone`
    handles whose clones share one list. `AppRouter::new(relays)` keeps its argument as the
    starting list.
  - `add` and the new relays of `set` reach open routes through `RouterWork::changes`. Routes only
    grow (A7), so `remove` and the relays `set` drops affect only routes opened later. The user
    accepted that ("if retroactively affecting is complex … then it doesnt matter").
  - `OutboxRouter::remove` of an indexer ends the searches it was running for unresolved authors and
    stops sending it kind-0/3/1xxxx publications routed later. An author whose every remaining
    indexer has answered concludes `NoList` at once; with no indexer left the author stays
    unresolved, as with none (A29).
  - `OutboxRouter::set_author_max_write_relays(Option<usize>)` and `author_max_write_relays()`: the limit
    is read on every publication pass, so a larger limit reaches open publication routes and a
    smaller one only later routes (A7). A new `OutboxRouter` has no limit. `OutboxConfig` (whose one
    field was only the setter's starting value, a second door for the same job) is deleted.
  - `Routers` keeps each router both as a `dyn Router` and as an `Any` of the value the app gave.
    `FavaRouting::router::<R: Router + Clone>()` and `Fava::router::<R>()` return a clone of the
    first installed router of type `R` in routing order. They **panicked** here when none was
    installed; since A34 they return `Option<R>` (still one door, no twin). The app therefore
    keeps no handle of its own.
  - The REPL: `$fava.router("AppRouter")`, `("OutboxRouter")` and `("FallbackRouter")` (the language has no
    bare type name, so the type is text). It installed all three here; since A33 a script installs the ones it builds,
    and a name that is not installed is the line's error. The `routing` module's `outbox()` and
    `fallback()` are deleted: `$fava.router("OutboxRouter")` and `("FallbackRouter")` are the one door.
- A32. **Router crate paths and type names (2026-11-03; built).** The crates live at
  `crates/routers/app`, `crates/routers/outbox` and `crates/routers/fallback`; the package names
  stay `fava-router-app`, `fava-router-outbox` and `fava-router-fallback`. The types are
  `AppRouter` (was `AppRelays`), `OutboxRouter` (was `Outbox`) and `FallbackRouter` (was
  `Fallback`). The user's first wish, the path `fava::routers::{Outbox,App,Fallback}Router`, is
  parked. `fava` re-exports none of them: an app imports each from its own crate
  (`fava_router_app::AppRouter`, `fava_router_outbox::OutboxRouter`,
  `fava_router_fallback::FallbackRouter`), because `fava-router-outbox` depends on `fava` and
  `fava::OutboxRouter` would be a cycle. The parked idea the user's "park" leaves open: routers
  receive their reads through a trait so they stop depending on `fava`, which would allow
  `fava::routers::..`. Nothing builds toward it until he picks it up. The REPL names are
  `$fava.router("AppRouter")`, `("OutboxRouter")` and `("FallbackRouter")` (A31).
- A34. **Routers are listed at `Fava` construction and built by `build` (2026-11-04; updated 2026-12-02 by A35).** The user's words
  are in [the ledger](../EXPLICIT_REQUIREMENTS.md), fava, "Construction does all the setup":
  `OutboxRouter::build([ "wss://relay1", "wss://relay2" ])`, `AppRelaysRouter::build([ .. ])`
  and a list of both in the `Fava` setup. Decisions, the agent's, checked by an Opus review:
  - `AppRouter::build(relays)` and `OutboxRouter::build(indexers)` take their starting relays
    (the user's `build([..])`); `FallbackRouter::build()` takes none, because the user named only
    the other two and A29's no-initial-set ruling stands for it. Each returns `fava::PreparedRouter`,
    one concrete type, so `[app_relays, outbox]` is one list with no closure, boxing or `.into` by
    the caller. Each crate's `new` is private. This supersedes A29's "`new` takes none" for the app
    and outbox routers; `add`, `remove` and `set` stay the runtime door.
  - `PreparedRouter` lives in `fava`, because building a router needs `&RouterContext` (was `&Fava`
    before A39, 2026-12-03) and `fava` must name no router crate; `fava-router-app` and
    `fava-router-fallback` therefore depend on `fava`.
    `PreparedRouter::new(Fn(&RouterContext) -> R + Send + Sync)` is the one constructor, also the
    door for an app's own router. **Changed 2026-11-06 ([Swift bindings](swift-bindings.md) A13):**
    it is `Clone`, a recipe that builds one router for each `Fava` it is listed for; it took a
    `FnOnce` and was not `Clone` before.
  - The handle comes from `fava.router::<R>()`, which returns `Option<R>` (A31 had it panic): `None`
    when no router of type `R` is installed, and inside a build closure. `FavaRouting::router`
    returns the same `Option`.
  - `FavaRouting` keeps its uninstalled state and the routes it retains until `install`, which
    `Fava::new` calls once ([fava](fava.md) A49).
- A33. **The REPL's routers are installed by a script (2026-11-03; built; changed the same day by
  [E2E apps](e2e-apps.md) A100).** The user's "REPL router flags" request first became the flags
  `--routers`, `--app-router-relay`, `--outbox-router-relay` and `--fallback-router-relay`, then a
  config file and `setup!` (A98); all of them are deleted. A `Fava` has no router until a
  statement installs them (**superseded by A34 for the REPL too: the statements below built and
  installed them after `Fava::new`; the REPL now lists them in `Fava::new`**):
  `AppRouter::new(relays)`, `OutboxRouter::new($fava)` and
  `FallbackRouter::new()` build them, `Routers::new().with(..)` lists them in the order they run
  (the fallback last, because it covers what the earlier ones leave, A18) and
  `$fava.routing().install($routers)` installs them once; a second install is the line's error,
  where the Rust call panics. The variables that held the routers are the handles, so `$fallback_router.add('relay2')`
  works as the user wrote. `$fava.router("AppRouter")` stays as the REPL's binding of
  `Fava::router::<R>()` (A31); for a router that is not installed on that `Fava` it is the line's
  error, where the Rust call panics. The e2e scripts install the routers they use
  (`showcase/routing`: app, outbox and fallback; `showcase/publication-progress`: outbox and fallback), and add relays
  through the variables.

- A35. **Router builder consistency (2026-12-02; built).** Following [fava](fava.md) A56, every
  built-in router whose options or initial relays need to exist before installation uses the same
  pre-build pattern so restored publications see the configured router on their first route:
  - `fava-router-outbox` replaces `OutboxRouter::build(indexers)` with
    `OutboxRouter::builder(indexers).author_max_write_relays(Option<usize>).build()` returning
    `PreparedRouter` (and UniFFI `OutboxRouterBuilder(indexers:)` replacing `outboxRouter(indexers:)`).
    Runtime `add`, `remove`, `set`, and `set_author_max_write_relays` remain unchanged.
  - `fava-router-fallback` takes initial relays in `FallbackRouter::build(relays)` (matching
    `AppRouter::build(relays)` and UniFFI `fallbackRouter(relays:)`). Passing an empty iterator
    `FallbackRouter::build([])` starts with no relays.
- A36. **Excluded list kinds for publication recipient routing (`10_000..=19_999`) (2026-12-03;
  built).** The user excluded `kind:3` and `kind:1xxxx` on 2026-07-11, and
  `kind:3` and "any kind of list (`10xxx`)" on 2026-12-03. `fava_routing::recipients` excludes
  `kind:3` (`KIND_CONTACT_LIST`) and the full replaceable range `10_000..=19_999` (rather than only
  `10_000..=10_999`), returning an empty set so neither `fava-router-outbox` nor
  `fava-router-fallback` routes to their `p`-tagged pubkeys. This keeps one replaceable/list range
  across `fava-routing` and `fava-router-outbox`'s indexer kinds (A13).
- A37. **Distinct valid pubkey counting for the `>= 5` recipient limit (2026-12-03; built).**
  For non-list kinds, `fava_routing::recipients` counts distinct valid recipient
  public keys parsed via `PublicKey::from_hex`, rather than raw `"p"` tag entries. When the
  deduplicated set contains 5 or more pubkeys (`len() >= 5`, allowing at most 4), it returns an
  empty set so neither `fava-router-outbox` nor `fava-router-fallback` routes to any `p`-tagged
  recipient. Duplicate `p` tags for the same pubkey and malformed `p` tag values do not inflate the
  count.
- A38. **Combined `"p"` and `"P"` recipient counting on `kind:1111` comments (2026-12-03;
  built).** On `kind:1111` (`KIND_COMMENT`, NIP-22) only, `fava_routing::recipients`
  includes valid hex pubkeys from uppercase `"P"` tags (which carry the root author on nested
  comments) alongside lowercase `"p"` tags, and applies the `>= 5` threshold (A37) to their
  combined deduplicated set. All other kinds ignore uppercase `"P"` tags.
- A39. **`RouterContext` in `fava` and strict bottom-up DAG (2026-12-03; built;
  amends A12, A16, A17, A34).** Following the user's 2026-12-03 09:50 UTC clarification and 10:06
  UTC selection of Option B ([fava](fava.md) A58):
  - `RouterContext` (`#[derive(Clone)]`) and `PreparedRouter` stay in `fava` (zero new crates).
    `PreparedRouter::new<R: Router>(build: impl Fn(&RouterContext) -> R + Send + Sync + 'static)`
    passes `&RouterContext` instead of `&Fava`.
  - `RouterContext` exposes only the lower-layer owners below `FavaRouting`: `events() -> FavaEvents`,
    `observations() -> FavaObservations`, `pool() -> FavaRelayPools`,
    `session() -> Live<Option<Session>>` (read-only), and
    `subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder`.
  - `RouterContext::subscribe` reuses `fava`'s exact `SubscribeBuilder` with `routing: None`,
    calling `FavaSubscriptions::subscribe_unrouted` ([fava-subscriptions](subscriptions.md) A51).
    Routers keep `.use_relays(false)`, `.only_on_relays([relay])`, `.on_change(...)`, `.on_eose(...)`,
    `.on_closed(...)`, and nested `LiveQuery` ergonomics without being able to invoke routing or
    form an ownership cycle.
  - `fava-router-outbox` stores `RouterContext` (not `Fava` and not `WeakFava`), so dropping all
    `Fava` handles immediately drops `fava::Inner`, `FavaPublications`, `FavaRouting`, and
    `OutboxRouter::Shared` (aborting all held tasks) with zero strong reference cycles.
  - `fava-router-hints` (`RelayHints::build() -> PreparedRouter`, zero arguments) stores
    `ctx.events()` (`FavaEvents`) and runs `FavaEvents::query(&[FilterSnapshot::new().ids(ids)], None)`
    once at route open (A12).

## Design

A read or publication is routed when relay work is enabled and no exclusive set is supplied
([fava-scope](scope.md)). Explicit `on_relays` supplement incremental router destinations.
An exclusive set is the entire work set and consults no routers. fava-subscriptions ask `FavaRouting`
for a route per request and send each routed relay its
filters ([fava-subscriptions](subscriptions.md)); fava-publications ask for a route per implicit publication
and send to each relay it holds ([fava-publications](publications.md)). Neither knows which routers
exist. Local and private relay URLs are routed like any other (A25).

### Routers

The app lists its routers, in the order they run, on `Fava::builder(..).routers(..)` ([fava](fava.md) A56, A34, A35):

```rust
let fava = Fava::builder(store, cache, FavaRelayPools::builder(transport))
    .routers([
        OutboxRouter::builder([indexer])
            .author_max_write_relays(Some(2))
            .build(),
        FallbackRouter::build([fallback_relay]),
    ])
    .build()?;
fava.router::<FallbackRouter>().unwrap().add(extra_fallback_relay); // open routes gain it (A29)
```

A router uses existing lower-layer owners through `fava::RouterContext` (`events()`,
`observations()`, `pool()`, `session()`, and unrouted `subscribe(...)` reusing `fava`'s
`SubscribeBuilder`), with no router-only lookup trait and no ability to invoke routing (A17, A39).
`fava-router-outbox` uses `ctx.subscribe(...)` with `.use_relays(false)` and
`.only_on_relays([indexer])` (A16); `fava-router-hints` uses `ctx.events()` (`FavaEvents`) for
literal one-shot cache provenance (A12). `fava-router-outbox` depends on `fava`; `fava-router-hints`
depends on `fava`, `fava-events`, `fava-event-model`, `fava-primitives`, and `fava-routing`. `fava`
and `fava-routing` depend on no router crate outside their tests. A `Fava` with an empty router
list routes nothing (A3).

A router implements `Router::open(&RouteRequest) -> Box<dyn RouterWork>` (A4). The request is the
whole read or publication as made (A6): `RouteRequest::Read` gives every filter and the read's
`nevent` references; `RouteRequest::publication(event)` carries the retained event snapshot in
`RouteRequest::Publication(Arc<Event>)`. `recipients(&Event)` extracts a publication's recipient
public keys with the existing public-key parser: it returns an empty set for `kind:3` and
`10_000..=19_999` (A36), reads uppercase `"P"` alongside lowercase `"p"` on `kind:1111` comments
only (A38), and returns an empty set when 5 or more distinct valid recipient pubkeys are present
(at most 4 allowed; A37). `RouterWork::routes(earlier)` answers at once
from one read of what the router holds, given the destinations earlier routers picked, as
`RouterObservation { destinations, finished }` (A4, A27). Each destination is
`Destination { relay, filters, covers }` (A5). `RouterWork::changes()` wakes the engine when
the answer may differ.

### The route

`FavaRouting::route(RouteRequest)` returns a `Route` (A8). On opening, and whenever any router's
`changes()` fires, the engine runs one pass in the app's order (A7):

```rust
let mut earlier = Vec::new();
let mut finished = true;
for work in &route.works {
    let observation = work.routes(&earlier);
    finished &= observation.finished;
    earlier.extend(observation.destinations);
}
route.selected.add(earlier); // relay -> filters; nothing removed
// Publish accumulated destinations and `finished` together.
```

The first pass runs inside `FavaRouting::route`, so a new route already holds every relay the routers
know from memory. Results stream in: when a router learns something (a relay list arrives, a
referenced event is seen), its `changes()` fires and the route grows. Dropping the last `Route`
handle drops every router's work for it and releases the lookups it opened.

Every `RouteState` update gives the destinations usable now plus whether discovery has finished.
Reads place demands on its relays and
publications start its sends as soon as their event is accepted; neither waits for every router
or pubkey to finish.

Consumers read `Route::snapshot()` or `Route::live()`: a `RouteState` with `revision` and
`destinations()`, each a `SelectedDestination` with `relay()` and, for reads, `filters()`, and
`finished()` (A9, A27).
Router names, order, coverage and reasons are not part of it (A10). A publication exposes its route
through `Publication::route()` when it is routed.

### Built-in routers

| Router | Picks | `covers` | Lookups | Wakes |
| --- | --- | --- | --- | --- |
| `AppRouter::build(relays)`, relays by `add`, `remove`, `set` (A31) | its relays, with every read filter (A11) | none | none | when its list changes |
| `RelayHints::build()` | `e`/`a` tag hints (and `E`/`A` on `kind:1111`), relays where cached events named by `ids`, `#e`, `#q`, `#E`, or publication `e`/`E` tags were seen (A12) | none | one `FavaEvents::query` at route open via `RouterContext::events()` | never; retains the original lookup |
| `OutboxRouter::builder(indexers)` with `.author_max_write_relays(Option<usize>).build()`, indexers by `add`, `remove`, `set` and the limit by `set_author_max_write_relays` (A29, A31, A35) | reads: authors' write relays, or without authors the `#p` pubkeys' read relays, two per pubkey across all of them; publications: author's write relays, capped only by `author_max_write_relays` when set, recipients' read relays two per recipient, and the indexers for kinds 0, 3 and 1xxxx (A13) | the authors or `#p` pubkeys each relay serves (none for kind 0/3/1xxxx indexer destinations) | cache-only held subscriptions; one shared indexer lookup per unknown set (A15) | when its map changes |
| `FallbackRouter::build(relays)`, relays by `add`, `remove`, `set` (A29, A31, A35) | its relays for uncovered `authors`/`#p` read pubkeys, uncovered publication pubkeys, and uncarried non-`authors`/non-`#p` read filters (A18) | the uncovered pubkeys | none | when a relay is added (reruns with the others) |

`FallbackRouter` is the last router, not a role (A19).

`OutboxRouter` holds one bounded map from pubkey to its selected relay list or to "looked up, none found"
(A14). Once a pubkey has an entry, routing reads only the map for it: no indexer request and no
cache read. Pubkeys without one are read from the event level and then asked of the indexers
through one shared, fixed-relay, unrouted subscription (A15, A16, A17). Indexers are asked only
for relay lists, and they receive a publication only when its kind is 0, 3 or 1xxxx (A13). For a publication `OutboxRouter` adds every
write relay of the author by default, or the configured number of candidates, and for its
`recipients(&Event)` (A36–A38) together, the relays the read rule picks (two per recipient, shared across recipients).
The router keeps the map current from its relay-free scoped kind-10002 subscriptions, so a selected
relay list that arrives for any reason updates it without relay work. It decodes relay-list meaning
and consumes the event level's choice; generic
event replacement is not the router's responsibility. Indexer lookups track whether each pubkey
was found and when the search completes, without a second writer of selected lists.

Example: Alice replies to Bob, with `OutboxRouter` then `FallbackRouter([F])`, Bob's list cached (read relay
`B1`) and Alice's not.

```text
pass 1:  fava-router-outbox -> B1 covers {bob}; fava-router-fallback -> F covers {alice}; route {B1, F}
Alice's 10002 arrives (write relay A1): fava-router-outbox reports a change
pass 2:  fava-router-outbox -> A1 {alice}, B1 {bob}; fava-router-fallback -> nothing; route {A1, B1, F}
```

Pass 1 needs no network, so offline the publication is queued for `B1` and `F` at once; `A1` is added
when Alice's list arrives, and `F` stays.

A router reports "finished" in its `RouterObservation` (A27). Once every router has, the route's
`RouteState::finished()` is true and its destinations are complete; a routed publication then closes
its destination set and can become terminal ([fava-publications](publications.md)).

### Requested, not met by master

The user decided these; master does not do them.

- A runtime-only view of why each relay was picked: "ideally … this stuff is very cherry-on-top and
  shouldn't add much complexity or code at all" (2026-09-10 10:31). Hedged. Master records no
  reason (A10).
- Relay hints in every NIP-19 reference reach routing, and an `naddr` without hints is found
  through its author's relay list: the user expects the library to "deal with relay hints in the
  bech32, outbox" for `nevent1`, `naddr1`, `npub1` and `nprofile1` (2026-07-12 18:06, NMP) and
  describes an `naddr1` with no hints being fetched from its author's relays (2026-07-12 19:28,
  NMP). Hedged: both were said while designing NMP content rendering, the first as a question
  ("…, right?"). Master passes no references to routers;
  `naddr` and `nprofile` hints never reach routing. An `naddr` filter names its author, so
  `OutboxRouter` already finds it through the author's relay list.
