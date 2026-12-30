# fava-relay and fava-relay-pools

One relay: its single connection while something needs it, the REQs and sends on it, its
authentication state, its NIP-11 document, and the pool of single-socket relays per URL. Which relays to ask is
[fava-routing](routing.md); what an app observes is [fava-subscriptions](subscriptions.md); accepted events
are [fava-events](events.md); AUTH decisions are [Authentication](authentication.md); durable sends are
[fava-publications](publications.md).

## Requested

Messages before 2026-09-03 come from the user's sessions in the fava and NMP repositories, the
earlier libraries fava2 replaced; the user treats the three as one product with one set of
behaviors, so their directions about relays still apply. Names in them (`nmp`, `fava-observe`,
`fava-auth`, `RelaySession`, "lanes", "generation") belong to that older code, not to fava2.
Pasted agent text inside a message is not quoted as the user's.

> …
> yes #9 needs addressing, localhost, 192.168, tor-relays, relays like nostr.wine/$npub (yes, people do that)
> …

2026-07-12 14:55, Claude Code session `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`. In NMP, answering item 9 of an agent's review list; the archive of this session holds only the user's messages, so what "addressing" meant is lost. The first of the entries on local relay addresses; see 2026-08-12 and the 2026-09-24 08:17 decision below (A26). [fava-routing](routing.md) quotes it too.

> does nmp provide a way to consume nip11 docs reactively?
>
> like say for example we want to add to nmpui:
> * relay avatar primitive
> * relay name primitive
> * relay description primitive
> * relay status [connected, authed, reconnecting, whatever]
> …
> is there a reactive way to gather tha information such that we won't fire off a bunch of relay nip11 queries all the time (i.e. caching the result, aggregating multiple livequeries for the nip11, etc)
> …

2026-07-13 06:26, Codex session `019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`. A question to an agent about NMP: NIP-11 read by many consumers without a request each.

> doesn't "observe relays" sound like we are going to be watching for nip11 changes? nip11 is a single http call; not a stream

2026-07-13 06:36, Codex session `019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`. Reacting to an agent's proposal to "observe relays" for NIP-11.

> nmp should probably use supported nips for engine decisions
> …

2026-07-13 07:34, Codex session `019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`. Reacting to an agent's list of open NIP-11 questions. Idea, not settled; fava2 reads no `supported_nips` (A27).

> …
> 2. ideally the app is able to peek into what events came from what relays, again, just as something that engine.observe or livequery or whatever, already provides apps (again, this is also required regardless of nip29; any REQ needs to be able to explain from which relays we receie different things).
> …

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Adjacent* (events, subscriptions): the relay hands each event on with the relay it came from (A12). The first point of the same message, about per-relay publishing answers, is quoted in [fava-publications](publications.md).

> …
> no, obviously I don't want things that are rejected permanently to be retried forever; and even things that are seemingly temporary like a relay offline or a rate-limit shouldn't be attempted forver!

2026-07-29 13:37, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Answering an agent's proposal to treat a rejection as permanent; said of NMP's publishing retries. *Adjacent*: it bears on how long a relay keeps reconnecting and rewriting a send (A4, A16, A30).

> for REQ: I still don't get what's "worker queue full"
> …
> what if the relay send OK=false saying that the user needs to auth? what if the app/user decides not to auth to the relay; what happens to the publish item then?, is the retry triggered always even if the relay was offline? It will retry the publish constnatly? What happens if I try to publish an event to a relay, the relay is offline, then I restart the app, will the relay be attempted to reconnect even if nothing else in the app is demanding connecting to this relay?

2026-08-11 10:55, Codex session `019ff043-06c3-79a0-b28d-37806a7fd939`. Questions about NMP's relay queues and retries. The last asks whether a relay is reconnected when nothing needs it.

> …
> is it me or this "worker queue" thing is very YAGNI?

2026-08-11 11:27, Codex session `019ff093-a289-73f0-82ad-c332659d3b20`. After an agent explained NMP's bounded per-relay command mailbox. fava2's relay has no such mailbox (A22).

> …
> so, if I publish 5 events while relay is offline, will NMP try to connect to that relay 5 times every 3, 6, 12.... until it succeeds?

2026-08-11 11:31, Codex session `019ff096-f1e1-7243-b4cb-77bc5a8812bc`. Reacting to an agent's description of NMP's redial timer for an offline relay. See the 2026-08-15 09:50 entry below.

> …
> 2. what happens if the user has blacklisted relay "a" in their relay blacklist nip-51 list -- even if pubkey 1 has that relay we shouldn't consider it -- but not even because the resolve_outbox should know about blacklisted relays, but whatever actually round robins publishing to relays could receive from the "connect to this relay" code that executes connections to ANY relay for ANY reason and we gate there and refuse with "blacklisted relay, won't connect"
> …
> also, food for thought, not something we need to address right away
> …

2026-08-11 18:07, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. Idea, not settled: a gate where every connection is made. fava2 has none (A26). The first point of the message is routing's.

> …
> 7. this is wrong; al that sounds just like an array with extra steps. The distinct meaning of what the relay array means is given by the context (nmp.groups(on: ...) vs nmp.publish(to: ...)) -- in the same way that a calculator doesn't need a Calculator::NumbersToMultiply and Calculator::NumbersToDivide -- they are just a bunch of numbers, the difference is whether you're doing `x * y` or `x / y`.
>    Refusing emptiness, canonicalizing & deduping should belong in lower layers (i.e. it doesn't make sense to canonicalize and dedup both at the nmp.groups() and at the nmp.publish() and everywhere else that takes an array of relays; it belongs in a lower level primitive where REQing and EVENTing converge).
> …

2026-08-12 15:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Answering an agent's proposal of separate relay-set types per use. *Adjacent* (scope, routing): relays are plain relay URLs everywhere (A25).

> but this is, in no way, specific to nip29, all relays we discover and evaluate need to folllow the same provenance checking; if a relay hint in an event points to ws://localhost we equally need to say "who pointed us to this relay? was it the very user via an event they signed? was it a relay explicitly provided (i.e. app relay, outbox relays), no? then not to immediately be trusted)

2026-08-12 19:05, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Answering an agent's NIP-29-specific trust design for discovered relays.

> nah, you are over-indexing, this is not a security vulnerability, I don't think, this is mostly, "don't make the user try to publish to ws://localhost because someone left a stupid relay hint or something" that's the "protection"
> …

2026-08-12 19:26, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Narrows the entry above: the concern is a stray hint, not security.

> …
> let's explore more, what if it's by default, we never connect to localhost or 192.168.. etc, unless its app relay or indexer or something like that.
> …
> I don't know, it's just an intuition that that might be a plausible easier/simpler solution?

2026-08-12 20:34, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. After calling the agent's provenance design YAGNI and a patch. Idea, not settled. Changed on 2026-09-24 08:17 (below): no local-address filtering for now.

> …
> in my mind, reconnecting to r2 should have as a side effect the attempt to publish anything that we is in the publishing queue (and for that matter REQing queue) waiting for r2 to become available.
> …

2026-08-15 09:13, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`. Said of NMP. In fava2 a relay writes its held REQs and sends on every new connection (A5, A16).

> the relay retry is global, right? if two events are waiting to be published against r1 we don't try to reconnect twice per cycle, right?

2026-08-15 09:50, Codex session `01a004c2-081b-7292-832b-14358e906033`. A relay has one reconnect loop, however many operations wait on it (A4).

> what would be the right design to prevent trying to reach a relay forever that's is permanently offline? give me some DIFFERENT suggestions

2026-08-15 10:55, Codex session `01a004c2-081b-7292-832b-14358e906033`. Said of NMP, in the same session, after asking at 09:38 whether NMP gives up on a relay that never comes online. A question, but it names the aim: not trying a permanently offline relay forever. Bears on A30; fava2 never gives up on a relay while something holds it (A4).

> we need to have a way to kick out writes that are waiting for a relay to show up; i.e. if a write intent wants to publish to r1,r2,r3 and r3 has been unreachable for a month, we can't let that write intent feel "incomplete" -- there should be a point where that write intent says "yeah, kinda done, we couldn't publish to r3"
> …
> this is fresh design, we're $whiteboard ing

2026-08-15 11:24, Codex session `01a004c2-081b-7292-832b-14358e906033`. *Adjacent* (publications, which quotes it in full). An idea, said of NMP; it bears on whether a send stops being written again (A30).

> this is not a bug, I don't think this will ever be a real issue, it sounds completely made up problem

2026-08-17 11:41, Pi session `01a00f23-e7b5-731b-8bd6-f3c65706d130`. Answering an agent that listed NMP's unbounded relay-to-engine inbox as a known defect. *Adjacent* (product): fava2's relay queues are unbounded (A22).

> 1. apps need to be able to show exactly what the relay responded both with ok=true and ok=false
>
> 2. no need for ack time on when the relay answered
> …

2026-08-17 15:52, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Answering an agent's questions on publishing receipts. *Adjacent* (publications): a send's answer carries the relay's message (A16).

> 1. yeah, I don't need so much visibility into backing off, I don't care, whatever is easiest
> …

2026-08-17 17:11, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Answering an agent's question whether apps see reconnect backoff. No backoff state is public (A4).

> collapsing queries needs to happen:
>
> 1. at the relay level (that's where aggregation happens)
> 2. it must check for "does a filter that is = or a superset of this other filter already exist or is scheduled to exist"?
>
> that whole hashing thing is completely stupid I think

2026-08-17 20:27, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. Answering an agent's filter-hashing design for sharing REQs. fava2 covers a filter by any open superset with the same `since` and `until` (A8, A31).

> jesus, all this is suppsoed to already exist, I've talked about this a million times; how is this not already written as some fucking docs/ thing???!

2026-08-17 20:28, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. Same thread: the REQ-sharing rules are to be written down.

- An agent said "NIP-42 visibility is connection-scoped"; the user agreed ("yeaht that makes sense", 2026-08-17 21:48, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`). Said in the NMP sessions of what a relay shows a connection: AUTH is answered per connection, which is why connections are identified by URL and account (A1, A20). What was read over AUTH is not kept per connection: events read over one account's connection are visible to every account's scope, as the user decided on 2026-09-11 (item 9); that is [fava-scope](scope.md)'s A12 and [Authentication](authentication.md)'s A20.

> A relay that keeps failing eventually gets given up on: yes, give up after a while
> Don't hammer relays the instant the app reopens: yes, obviously
> …

2026-08-18 21:01, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Answering, line by line, an agent's design table for NMP's publishing store; each line before the colon is the agent's. fava2 never gives up on a demanded relay (A4); the user said it should (A30).

> an app can retry a specific relay later just by sending a new publish of the raw (signed) payload, exactly like they are able to publish someone else's event to a relay they want -- no need to "retry" the same write intent.
> …

2026-08-18 21:40, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Adjacent* (publications): sending a signed event to one relay is an ordinary relay send (A16).

> yeah, I hate "atom", I hate "lane", "generation", "demand" these are terrible terrible names

2026-08-19 09:11, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Agreeing with an agent's list of bad NMP names. From 2026-09-09 the user describes relays in terms of "demand" themselves (below); fava2 keeps the word out of the public relay API, where the demand handle is `RelayConnection` (A2).

> should there be an nmp-relay or some shit like that then?

2026-08-19 09:19, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. After an agent found NMP's AUTH code had no owner.

> for NDK I had to break responsibilities of relay's networking and relay's query execution into very distinct modules -- I would expect the same to hold here: how to aggregate subscriptions at the relay level, how to execute them, state of active subscriptions, etc, is a very different concern to networking with the relay

2026-08-19 09:22, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. In fava2 socket I/O is `fava-transport-websocket`'s and a relay's REQs are `fava-relay`'s (A1). See also 2026-09-09 21:09.

> …
> REQ-HIST-002: let's not do any automatic negentropy, at least not for now; apps that know they need to do a lot of syncing can explicitly demand negentropy syncing.
> …

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Ruling on an agent's candidate requirement for NMP history sync. fava2 has no negentropy (A27).

> … Exact query filter? Should be if a query was contained. No need for exact
>
> If query kinds 0 authors [1, 2] has been ran then kinds 0 authors [1] should match

2026-08-24 05:41, Pi session `01a03078-d129-7825-a2d9-4cfe4666ef31`. Answering an agent's plan for fava's outbox routing to reuse only "exact" earlier indexer queries. It was said of reusing a completed query, which is [fava-routing](routing.md)'s, not of sharing open REQs; it is the same containment rule as "= or a superset" (2026-08-17 20:27) and bears on it by analogy (A8). Reusing completed queries itself was kept out of the primitives on 2026-09-12 09:19 (below).

> The problem where running a simple observe would create relay connection right of the gate and, you know, in a synchronous way and all that stuff where if the relay is not online, it blocks the app and whatnot.
> …

2026-08-24 06:13, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. About a fava defect: opening an observation must not wait on a connection. A fava2 REQ returns at once and connects in the background (A3).

> but why? why can't we get rid of boundedness itself?

2026-08-26 13:49, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Answering an agent that kept finite bounds on hostile-input queues, retained diagnostics and concurrent work, among them fava's 1,024-entry observation report queue. *Adjacent* (product).

> fava opens a relay connection per account always? regardless of whether the connection has been nip-42 authed?

2026-08-31 10:23, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. A question about fava's per-account sockets, answered next.

> …
> 2. yeah, I guess the simpler solution would be that each connection to a relay is associated with the logged in account? that would certainly be the easiest? if the app is unauthed, the moment the app logs in all unauthed connections "belong" to that pubkey?

2026-08-31 10:32, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Idea, not settled; changed by the 2026-09-01 15:50, 2026-09-18 10:14 and 2026-11-02 entries below: one connection per relay URL, unattributed until it authenticates. [Authentication](authentication.md) quotes the first point.

> this is all too complicated and a bit bikeshedding -- can't we delay the "bob has active subscriptions but it was unauthed on r1.com, alice had to auth on that same websocket so now bob is authed as alice on the connection to r1.com"? it's such an obscure bug that I would prefer not to stall on this
> …

2026-08-31 10:39, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Same topic; the shared-socket identity case is deferred, not decided. See 2026-09-01 15:05.

> if fava-observe really decoding frames that come from the relay??? that seems insane SRP violation

2026-08-31 10:47, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> I think there's a violation in it where frame decoding is happening in different crates, a crate provides the function to decode a frame, but shouldn't frames be decoded in a single place and then something happens so the frame that comes in goes to whatever needs that particular message from the relay in already encoded form?
> …

2026-08-31 11:01, Pi session `01a05778-1709-757a-8615-ff510ce0c0d4`. A relay message is decoded once, as it arrives, and routed inside the relay to what it answers (A21).

> …
> 4. fava-wire or fava-relay or whatever the fuck sees the frames from the relay sees something from the relay that implies authentication is desired (could be the relay sending "AUTH" at any point, could be an OK or CLOSED with "auth-required: " -> this triggers execution of auth policy, the relay would stay in state auth required
> 5. the user can choose to reject or accept or ignore
> 5a. if they accept the auth happens and the relay goes into authenticated state, which causes the existing observe/publish calls that were pending to continue
> 5b. if they reject the relay goes into authentication rejected or something, which causes the existing observe/publish calls to represent that finalized state
> 5c. if the app chooses not to do anything it just remains in pending and nothing happens
>
> this is DIRECTIONALLY what I have in mind, not that it must be taken literally

2026-08-31 12:36, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. The message opens with "yes", agreeing to an agent's eleven-point restatement of what the user wanted from authentication, then adds the steps quoted; [Authentication](authentication.md) lists the eleven points and the two later changes to them. *Adjacent* (authentication, which quotes the whole message): whatever reads a relay's frames is what notices a relay wants authentication.

> this is a terrible design, isn't it? should a single crate decode the relay's message and route it to the right consumer of that message?
>
> for example if a subscription on relay1 was created with id sub1, shouldn't whatever receives subscriptions' events receive the payloads it cares about?
>
> or if I try to publish something shouldn't the thing that is doing the publishing receive whatever comes back for that [ "EVENT" ] it ends up publishing?
>
> this current design sounds like a free-for-all

2026-08-31 12:40, Pi session `01a057cb-16cb-7fc6-a799-0df50038e4de`. Answering an agent's account of fava's socket reader, which fed every frame to several consumers that each decoded it. The user sent the same words to two other agents minutes later.

> nip01 IS nostr, and it is MANDATORY -- transport staying ignorant of nip-01 is completely pointless; if that's what costs these insane architecture then that's absolutely not worth it.
> …

2026-08-31 12:46, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Rejecting an agent's argument that the transport should stay ignorant of Nostr. The same point went to two other agents minutes later. `fava-relay` owns the NIP-01 frames and the transport contract speaks them (A21).

- An agent asked how much of a transport rework to take on: typed frames only, typed frames plus routing each frame to what it answers, or a new crate above a byte-only transport. The user chose "Typed frames + routing" (2026-08-31 13:17, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`).

> I think this is wrong; these things shouldn't be creating envelopes on their own
>
> it should be something more like
>
> relaySession.event(\<event-payload>)
>
> or
>
> relaySession.req(\<filters>)
>
> etc
>
> otherwise we're leaking envelope construction everywhere
> …

2026-08-31 13:45, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's example in which publishers and queries built `["EVENT", …]` and `["REQ", …]` themselves. In fava2 these are `Relay::send` and `Relay::req` (A1).

- An agent asked how the verbs change should relate to an earlier routing proposal; the user chose "One change, [replace]", whose description was that the relay session "speaks NIP-01 in both directions: verbs out (event/req/close/auth), routed messages in" (2026-08-31 13:54, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`).

> …
> As for subid I don’t have a strong preference either way; I would think that if an id can clash with another id the one that knows all the current ids would be better positioned to choose the right id instead of the consumer asking for an id that might be used

2026-08-31 14:37, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent that asked whether the query planner or the relay session should mint subscription ids. The relay mints them (A10). The first paragraph, about deleting an app, is [E2E apps](e2e-apps.md)'s.

- An agent proposed plain `fava-<counter>` subscription ids with no label; the user agreed ("yes, fold it in", 2026-08-31 15:21, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`).

- An agent's review of the same change found that refusing to open a relay session whose NIP-11 declared a maximum subscription-id length below fava's could not be built, and proposed an id width within NIP-01's guaranteed 64 instead; the user answered "yes, that fix is correct." Item 7 of the review asked whether refusing a second in-flight send of the same event to the same relay is a guard or a rule, since both callers want the same `OK`; the user answered "shouldn't be rejected at all." (2026-08-31 15:38, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`; the review's items are in that session's transcript). Two sends of one event are two sends (A16).

> …
> also, the "regroup" concept; I never asked for that -- I really wouldn't mind completely dropping support for that altogether if it simplifies things

2026-08-31 16:32, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's design in which a new REQ could close an open relay subscription and reopen a wider one.

> …
> if I understand what youre saying correctly, this whole thing is to close a subscription that matches a signature of another subscription, for example if there's a kinds:[1], authors:[1] active and a new request in the same relay comes for kinds:[1], authors:[2] -- this "regroup" thing, if I understand correctly, closes the active subscription and creates a new one like kinds:[1], authors:[1,2]?
>
> is that it?
>
> what I DO want to keep, what we MUST keep, is if the first subscription hasn't executed yet (since there's a debounce for it), and the second REQ comes in, they should execute as one (i.e. a kinds:[1],authors:[1] on relay 1 and another kinds:[1],authors:[1] on relay 1 which both reach the engine about the same time (I think the debounce is one frame, 16ms?) then they would be joined and execute as a single subscription, and, of course, if another subscrtipion like kinds:[1],authors:[1] comes in after any of them has executed already and its open we don't create another subscription.

2026-08-31 16:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The rule fava2 builds: REQs combine only while they wait to be sent (A6, A7, A9). The debounce length the user recalled is a question, not a number to keep (A6).

- An agent proposed that the relay session mint subscription ids and that the regroup machinery be deleted; the user agreed ("yes", 2026-08-31 16:48, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`).

> why call it "generation" then if it means connection? why use such obscure meaningless words?
>
> and yes, obviously when a new connection comes in the authentication is told and that's it... fucking obviously, and obviously anything should be able to know "the connection to this relay was reseted" as a first class citizen... aren't these things like fucking mega obvious???

2026-08-31 18:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent that asked how the authenticator learns of a new connection. In fava2 `Relay::connected` is the observable connection state (A19).

- An agent then proposed that anything holding a relay session can read connection resets from it directly; the user said to write it ("ok.... write it...", 2026-08-31 18:41, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`).

> this sounds like extremely complex machinery for basically comparing a string with another string and ignoring stuff that comes in if they don't match? can't this be massively simplify ?

2026-08-31 21:02, Pi session `01a0591f-9d4b-74d2-986c-6aeac169d377`. About fava's two-number "work epoch" that discarded replies from replaced relay work. fava2 compares one per-relay connection number (A13).

> Rename relay’s cone to connection since that’s a more clear name WorkEpoch is almost as bad as the other one.
> …

2026-08-31 21:36, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's proposal to rename fava's `RelaySessionGeneration` to `RelayConnection`; "relay's cone" is dictation for that name. In fava2 `RelayConnection` is the explicit connection handle (A2).

> 2. OH my fucking god!!! this should be SIGNALS! the connection moved from a state where the authentication was requested to a point where the authentication is either rejected by the policy or accepted by the policy, when it's accepted by the policy changes into authenticating and it either fails or succeeds, if it succeeds the connection is now authenticated as alice; the publishing resumes because the connection moved on to the state it wanted; if the connection had moved to state authentication rejected (by the policy) or authentication failed (by the relay) then the publishing goes into failed because authentication was requested to publish and the authentication didn't happen
>
> basically the publisher receives ok, failed, auth-required and goes into "I need to see a change in this connection's authentication state" and carries on from there.
>
> this is not so hard; it's a state machine with signals.
> …

2026-09-01 14:30, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's question of what wakes a publication parked on authentication. *Adjacent* (authentication, publications): a connection's state changes, and what waits on it carries on.

> why would the authenticator open a connection to a relay??!?!?!?!!??!?!

2026-09-01 14:57, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> …
> the authenticator shouldnt connect to any fucking relay!!!
> …

2026-09-01 14:58, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Adjacent* (authentication): AUTH is answered on the relay's own connection (A20).

> …
> A relay has a fucking current connect state liek connecting, or disconnected or fucking authentication requested, and fucking garbage like that
>
> fava-auth is listening for changes to state connection of what it fucking cares about, like a relay saying "the relay is telling us it wants us to authenticate"
> an app policy fucking code runs which allows the app to tell fava "yes authenticate", "no, don't authenticate" or to not say anything and the relay status remains in authentication requested
>
> fava-auth sends garbage into the fucking relay connection, not a fucking NEW connection
>
> if authenticated the relay connection transitions from "Unauthenticated" (NOT FUCKING "PUBLIC" Live you've been fucking using) to Authenticated(bob)
>
> If there were fucking REQs or fucking EVENTs waiting for a relay to go into state authenticated(bob) then fava-auth doesn't give two fucks, it doesn't know about that, the relay connection changing state is what fucking makes those things that were waiting to carry on.
>
> Again, fucking signals, state machines. Simple, known stuff.
> …
> Oh, no, alice has REQs under the relay on state Unuathenticated but now the relay is on state Authenticated(bob) -- this is such a corner case I really don't care which way it solves, I sersiouly don't either just ignore it or fucking close alice's REQs because her relay went away (relay1.com:Unauthenticated no longer exists; it's as good as relay1.com:Disconnected from the perspective of that fucking subscription; alice's active REQs on relay1.com are saying "I need to execute on relay1.com:Connected < x < relay1.com:Authenticated(alice)" -- but seriously -- this is sooooooo rare that I don't care
> …

2026-09-01 15:05, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Adjacent* (authentication): the relay's connection is what REQs and EVENTs wait on. The corner case at the end is left open (A20).

> if socket 1 is authenticated as alice, and the current account is bob -> fava.publish(bobsBuilder) would not find a relay1:unauthenticated nor a relay1:authenticated(bob), so from it's perspective there is no relay1 connection active -- it would, very roughly probably end up triggering a "I want a relay for relay1:unauthenticated" and the pool or whatever wouldn't find a relay1:connecting or anything with a state below relay1:authenticated(bob)
>
> so essentially fava.publish(bobsBuilder), when routed, for whatever reason, to relay1, would try to go and find a relay1.com with state equal or below authenticated(bob) and, because none is found (because the relay1:authenticated(alice) simply does not match, it would create a new connection (i.e. relay1.com:connecting -> relay1.com:connected)
> …
> actually perhaps this should just be two different states at the relay level:
>
> connectivity status:
> DISCONNECTED = 1
> CONNECTING = 2
> CONNECTED = 3
> ... (I don't know if there are more states actually)
>
> authentication status:
> requested
> rejected
> authenticating
> authenticated
> ....
>
> sometjhing liek that?

2026-09-01 15:50, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's question about which account authenticates a shared socket. fava2 keeps one connection per relay URL, unattributed until it authenticates (A1, A20); the two states are an illustration. [Authentication](authentication.md) quotes this too.

> …
> like a publish() might say, "I been told I need to publish to relay1.com, so I need to know when when relay1.com is in CONNECTED state", it just happen that it's already in connected state, but all publish() needs to know is "when relay1.com is in CONNECTED state transition state machine to send connection.event(\<payload>)" and the publish state machine has a thing that flips when it receives auth-required so that it goes back to "I been told I need to publish to relay1.com, so I need to know when when relay1.com is in CONNECTED state and in Authenticated(Bob)" and when/if relay1.com is in connected + authenticated(Bob) -> sends connection.event(\<payload>) again
> …

2026-09-01 22:07, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Adjacent* (publications): a publication hands its event to the relay and does not track connection steps (A16).

> > the per-relay Vec is unbounded if an app authenticates as many accounts.
>
> Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always

2026-09-02 05:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The first line is the agent's, quoted by the user. A relay's connections per author are not capped (A20).

> …
> removal of ANY polling, ANY arbitrary limitation, relay connectivity as state machines should be the model to follow in everything that makes sense to apply
> …

2026-09-02 22:14, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. From a `/goal` objective. *Adjacent* (product).

> …
> and plus, what if we send auth to a wrong relay? who cares? this should simply not have any protection whatsoever because who the fuck cares, seriously, all this machinery is unnecessary I'm pretty sure

2026-09-02 22:21, Claude Code session `897fd61f-1354-46bb-b87b-247d2a26e349`. Rejecting an agent's argument that fava's AUTH answer needs a compare-and-swap so it goes to the right socket. *Adjacent* (authentication): it bears on the checks fava2 makes before writing AUTH ([Requested, not met by master](#requested-not-met-by-master)).

> …
> fava.publish(builder) signs builder’s event and publishes using relay1:authenticated(Alice) if one of exists, or relay1:unauth
> …

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. *Adjacent* (accounts, authentication): which connection a publication uses.

> …
> The moment it gets to publish, whatever fucking crate says, here are the relays. Here is the relay pool. Oh, I see that you wanna publish as Bob in relay one dot com. Okay. I'm gonna fucking give you the relay one dot com that is authenticated as fucking Bob. Oh, I don't have one. Oh, but I have a relay one dot com that is un authenticated. Okay. I will fucking use that. Oh, the recent one. Okay. The recent connection to really one dot com. Okay. I'm gonna start a demand for connecting with the really one dot com. And the moment the fucking thing changes state from disconnected to connecting, and it reaches connected, then publication can carry on.
> …

2026-09-03 06:23, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. *Adjacent* (publications, authentication).

> 1. there should (almost) never be two ways of doing the same thing -- for example in fava we had routing engines having a different way of querying relays that was different to how apps queried relays. That's an immediate tell of a bad design.
> …

2026-09-03 08:06, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Adjacent* (product, routing): routers ask relays through the same `Relay::req` as everything else.

> is the nuance on how to group together subscriptions at the relay level (i.e. what can join, what can't) captured in the spec?

2026-09-03 11:16, Pi session `01a066f1-a7cd-7654-8cc3-235978de5fae`. Answering an agent's summary of pagination research.

> …
> does it even say how PRECISELY grouping subscriptions works at the relay level? what is the exact algorithm? I explained this very carefully in conversations
> does it talk about precisely how nip29 publishing can go and be part of multiple groups such that a user can say what defines "group1" from their perspective?
>
> if you consider this done then this is brutally lacking

2026-09-03 11:22, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Same demand, the same hour, in a fava session writing a single product specification.

> no that's wrong -- why do you think that

2026-09-03 11:38, Pi session `01a066f1-a7cd-7654-8cc3-235978de5fae`. Answering an agent's claim that two unsent REQs for `kinds:[0], authors:[1]` and `kinds:[1], authors:[2]` on one relay go out as one REQ with two filters, never as one merged filter, and that a live REQ is never rewritten. The user did not say which part was wrong. fava2 sends them as two REQs (A7).

> …
> Once we go online the publishing continues. Which might include all kinds of things like retrieving the p-tagged pubkey kind:10002 to get their list of relays (but this kind:10002 is just triggered by the outbox relay, not that publishing does anything to get it), connecting to the relay to publish it, handling relay authentication via the app policy if that's necessary, or handling connectivity failures with the destination relay, etc, etc. Again, all these things are not determined by the publishing code, they just might be triggered in their different local points that end up producing these types of effects.

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (publications): connecting and relay authentication are not the publication's work.

> …
> * what causes the creation/eviction of a new connection to a relay? for example if we connect to relay2.com because outbox router said that we needed to publish in that relay to satisfy a publication p-tagging someone that uses relay2.com, what owns a policy of "these are our current connections, we need to connect to this new relay, we need to disconnect from this unused relay, etc.

2026-09-03 21:22, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. One of three topics to investigate; the others are events' and authentication's.

> …
> if a publish fails because of X that should be of no concern to publish() [this is just ONE example of MANY], when whatever prevented the rest of the system from being in a state where a publish() can succeed, publish() should resume without it having to have ANY awareness of what was happening, all it knows is that it wants to publish eventX to relay1, anything outside that is completely irrelevant to it, but when eventX becomes publishable to relay1 then things proceed automatically (i.e. eventX gains a signature because the signer that was offline comes in and accepts signing it, or relay1 comes online, or we go online, or relay1 accepts our authentication, etc, etc)
> …

2026-09-04 11:32, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`. From a `/goal` objective about containing each part of fava. *Adjacent* (product, publications).

> …
> the one thing I didn't see spelled out is that any subscribers, and routers benefit from it, need to know when a relay sent EOSE so can know "there's no 10002 for pubkey 1"
> …

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`. Reviewing an agent's architecture notes. *Adjacent* (subscriptions, routing): a REQ reports the relay's EOSE (A11).

> "RelayReplayState" -- not sure what that is but it's a horrible name -- "replay" what's being replayed?
> …

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> …
> * I'm getting the slight impression fava-relays has too many responsibilities? maybe I'm wrong
> …
> * separating "ReadRelay" and "WriteRelay" as a type is kinda strange; doesn't the context tell us if we're reading or writing already? why separate it?
> …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Reviewing an agent's API shape for the query, routing, subscription and relay crates.

> shouldn't modules or crates or whatever just say "I want to publish to relay A" that means there's a demand for a connection to relay A, whenever it's satisfied the publishing happens as a side effect of that relay being connected. When the publishing is done or abandoned for some reason (e.g. the user cancels the publishing) the demand for that connection is removed.
>
> It's up to the relay pool code to decide "we need to connect", "we need to disconnect"
>
> same thing for REQs
> …
> as routes show up coming from the routing engines they are delivered to the thing that reconciles subscriptions at the relay level says "we have a new demand for kinds:[0],authors:[alice] on this relay", that thing says "ah, we already have a subscription open for that, I'll refcount += 1 it" when that query is no longer running the refcount is reduced by 1. When it reaches 0 takers it's closed.
>
> I'm speaking in very course, directionally correct ways, what I'm saying is not to be taken literally, it's just how very very high level it should work.
>
> but the questions
>
> * When does a decision become authoritative?
>
> when a demand for a resource (i.e. subscription, connection, etc etc)
>
> * What work does it authorize?
>
> whatever the system manages, a subscription doesn't say "connect to relay1", it says "this REQ needs to execute on relay1"
>
> * How long does that authorization last?
>
> when there are no more requests with a demand on the resource being demanded

2026-09-09 12:30, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Answering an agent's questions of when a decision becomes authoritative. The relay pool deciding to connect and disconnect is the user's placement; in fava2 each pooled relay decides from what holds it (A1, A2).

> …
> this is how things should work

2026-09-09 13:48, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Of an architecture document on resource demand that an agent wrote that day, at the user's request, from the entry above; the user gave its path before these words. The document's wording was the agent's, and this spec replaces it.

> …
> > Late attachment: joining an existing REQ must preserve initial-response history and source semantics. An old EOSE must not be presented as a freshly completed response.
>
> if theres a kinds:[0],authors:[alice,carol] on relay1 already executing and we receive a new kinds:[0],authors:[alice] on relay1 then, the second query would not execute at all, it would just increase the "refcount" (or whatever mechanism we use) of the running query; the current state of alice's kind:0 would come from the cache, of which we know for sure that we have the latest information relay1 would have served anyway.
> …

2026-09-09 19:37, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. The first line is the agent's, quoted by the user. *Adjacent* (subscriptions): what a joining REQ already missed comes from the cache (A9).

> …
> * app strts a live query for kinds:[0],authors:[alice] and 5ms later another for bob's kind:0, both are routed to relay1 -- what happens?
>
> * same thing but instead of 5ms later bob's kind:0 query arrives 5s later, what happens?
>
> I need to see exactly what happens in the proposed flow
> …
> what closes a filter, what opens a connection to a relay, what closes it, etc, etc.
> …
> also, if a fallback relay is used because the outbox router replies with EOSE and we dont have a 10002 for an author, and we REQ from the fallback, and later on the author DOES publish a 10002 and we receive it because the outbox's router 10002 was still subscribed, we DO NOT need to close the fallback relay's REQ, we just open a new REQ for the relay we want, but no need to remove the one from the fallback relay; once the observed query is no longer needed it just gets cleaned as normal.

2026-09-09 20:00, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Asking an agent for worked examples. *Adjacent* (routing, subscriptions): a REQ already sent stays until nothing holds it.

> but you understand that bob at 5ms, the relay already connected, it should compile at the relay level with alice's req, right? there needs to be a grouping of compatible filters at the relay level, that's what I'm getting at.
> …
> * if there was a query for alice,carol's kind 0 on r1 we can increase the recount of that query; it doesn't execute the same REQ again
> * we don't "recompute" queries that have already exeuted, if there was a kind 0 req for carol on r1 we don't "recompute" to close carol's kind 0 req to ask for carol,alice's kind
> …
> at a crate that handles the aggregation/grouping of compatible filters, for example at fava-relays, that knows "this one relay has all these subscriptions right now active and these 4 subscriptions pending (i.e. they are still in "debouncing" state or something like that), one of the "pending" might be kinds:[0], authors:[sussie] and the kinds:[0], authors:[alice] comes in -> they are compared and assessed they can merge so they get merged, when the debounce timer finishes they get executed as a single REQ, even though for the app's perspective they are totally independent queries; once both queries are no longer subscribed, they get closed together.

2026-09-09 20:33, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. The rule in full: compatible REQs waiting in the debounce become one, a REQ already open is shared, and nothing already sent is recomputed (A6–A9).

- An agent asked, with a 20 ms window "just for illustration", whether a REQ arriving 5 ms after the first restarts the grouping window; recommending the original deadline so arrivals cannot postpone sending. The user answered "original deadline" (2026-09-09 20:38, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`). The window length is the agent's (A6).

> yeah, but this is completely independent; the fact that you have to ask showcases the coupling problem WE STILL have, the moment a demand for a relay comes, completely irrespective of its a REQ or whatever, the connection process begins!

2026-09-09 20:42, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Answering an agent that asked whether connecting runs alongside the grouping window (A3).

> why would the REQ not have been sent? of course it should be sent immediately; the connection is established, we have everything. at 20ms the REQ is sent through the wire.
> …

2026-09-09 20:55, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Answering an agent that asked whether a REQ arriving after the deadline can still join an unsent group (A6).

> …
> Does it follow the architecture of a demand is placed asking for a connection and whatever subsystem is in charge makes the connection happen and signals the availability of the relay whenever its connected?
> …

2026-09-09 20:57, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. A question stating the model: the relay signals when it is connected (A19).

> …
> shouldn't we decouple fava-relay (connection, subscription tracking and mgmt) and fava-relay-pools where demands/queries for relay connections can be placed? NDK does this, there's an
> NDKRelay and NDKRelayPool and connectivity is one part of NDKRelay and relay subscriptions another part
> …

2026-09-09 21:09, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Asking for an agent to review the split against NDK's code (A1).

> …
> crates should present and receive demands, manage their own state, signal readiness, and remove all insane coupling and stupid yagni abstractions
> …

2026-09-09 21:48, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. From a `/goal` objective, repeated in three later turns. *Adjacent* (product).

> …
> [on new route for the event publication] -> fava-publications does something like `let relay = fava.get_me_relay(destination_relay)` -> (which signals a demand for the relay, i.e. if we are not connected to it we might try to connect to it)
>
> [on relay becomes available (whether because it was already connected or because it became connected) -> fava-publications does something like `let publishOnRelay1 = relay.publish(signed_event)` -> returns a things that emits signals when the relay publication status changes
>
> might change to Success -> we mark that route of publication as successful
> might change to AuthRequired -> we mark that route of publication as "auth-required" and adds a [on relay becomes authenticated by event.pubkey] -> relay.publish(signed_event) again
> might change to Rejected -> we mark that route of publication as failed with whatever reason came back
>
> This is just a gross/coarse example, not to be taken literally.
>
> I'm just saying that RelayDocumentState, RelayReadPhase, RelayReadEnd, AccountsAuthenticationSigner, PublicationRouting, MaterializationState, PublicationsCondition ... pretty much NONE of this shit needs to exist!!!!!
>
>
> A crate says "I need this" (e.g. a route to publish, a route to REQ) and things react and propagate!!!!
> …

2026-09-10 08:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Answering an agent's list of the relay and publication states then built. *Adjacent* (publications). The user pasted the same words to another agent a minute later.

> …
> 3. "  If two publications need the same event on the same relay with compatible access, they could retain one relay-publish resource and consume the same acceptance receipt. Different durable intentions do not necessarily require different network executions." => this is so irrelevant and so uncommon (i.e. publish event with id 1 twice on relay1 is idempotent) -- that this shouldn't be managed in anyway, KISS. No code needs to handle this since it literally has no effect.
> …

2026-09-10 08:35, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. The quoted sentence is the agent's. Two sends of one event to one relay are two sends (A16).

> …
> shouldn't that code, what actually executes a REQ in a query, live in fava-relays?

2026-09-10 09:13, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Asking an agent what it meant by "query running code".

> …
> it just might be, for example, that relays expose something like relay1.active_subscriptions() which allows outbox router to check "oh, there's an active subscription for this exact thing already in relay1, I'll choose that one" or "oh, relay1 it's at capacity, no new subscriptions can be created there so I wont even consider that one"
>
> or perhaps an even more flexible better design would be to have some central place that knows about all subscritpions that are active on a per relay level (I had floated the idea of having fava-relay-pools crate which would be a natural good place for this) so that outbox can ask something like "out of these relays, for this filter, what score would you give each relay?" so in the previous example it could say
>
> for REQ kinds:0, authors:[bob] I can choose among r1..r10, rank them.
>
> if r1 already has that exact query then that one is perfect, outbox doesn't need to know why, but it knows it has a score of 1.0, so, pretty good, that's a slum dunk and should be prioritized.
>
> r8, we are not even connected, so maybe we score it lower, like 0.5 or whatever.
>
> r10, we've attemtped to connect to that relay 5 times in the past hour and it always disconnects us after 10 seconds, fuck that relay, let's penalize it and give it a 0.3
>
>
> I don't know, just spitballing here

2026-09-10 11:10, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. Idea, not settled; see the next entry.

> …
> ranking relays, something for the future, to keep track of, not to do now at all, just something to consider so our design doesn't completely shut off that possibility
> …

2026-09-10 11:26, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent's open questions on the routers design. Relays keep no score (A26).

> "Resending those just repeats the same failure." => if the relay rejects the deliver it's not "waiting" its not "stopped", it's rejected... and with a reason (whatever the relay said)
>
> "resend path" => simple, if we tried to write the "EVENT" into the websocket and the websocket died or whatever, whenever the relay reconnects that would fire off the sending in the exact same way.
> …

2026-09-10 18:35, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The quoted phrases are the agent's. A send ends only on the relay's answer and is written again after a reconnect (A16).

> …
> RelayReadPhase => INSANELY BAD NAME!
>
> Connecting is not a state related to REQ! Writing is not a state related to REQ! receiving, authenticating, interrupted??!?!?! are you insane??!?!?!?!
>
> the relay is either connected or not, if it's not connected then any req that lands there is on pending, and when the relay connects it's sent to the relay, there is no "connecting" state for REQ, there is no "writing" state for REQ, we either called relay.req() or we fucking didnt! if we did, that's it! that's fucking enough. it can go into maybe some "limited" or "restricted", whatever the fuck nip-01 says about relays closing a REQ.  "Ended(why)", fucking retarded, is it active (as in, we sent the REQ), we do want to know "did it send EOSE?" but that's not a state, that's a flag on the query.
>
> RelayReadEnd => completely unfucking necesary, all this all your fucking YAGNI overengineering and retardedness. all this needs to be /simplify
>
> RelayDocumentState => fucking insanely bad name! jesus christ
>
> "Present" imagine calling it "present" ffs! Maybe "loading", maybe "error", but "present", just fucking show the document if it's fucking there, jesus christ
> …

2026-09-10 18:52, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Reacting to the relay REQ and document states then built. fava2's REQ state keeps EOSE as a flag beside its phase (A11, A29); its NIP-11 value is the document or why there is none (A17).

> a thing that gets the nip11 of a relay in.... fava-queries? what? why?

2026-09-10 19:19, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> …
> why fava.relay_document(relay) and not just relay.nip11() or something like that? or fava_relays::nip11.get(relay) or some bullshit like that, I don't understand how fava-queries even got close to getting the nip11 stuff, like seriously, it's sounds as absurd as putting it on fava-sign or fava-store-redb or whatever... why there? what magnetism did fava-queries had that even opened up getting the nip11 stuff there?

2026-09-10 20:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. NIP-11 is `Relay::nip11` (A17).

> …
> well that's fucking retarded! so we don't even have a relay thing? a relay struct or some shit like that? and you want to put it in the fava crate??!?!?!??!? WHY!??!?!?!
> …

2026-09-10 20:08, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent that found no public relay handle and proposed pass-throughs in `fava`. The handle is `Relay` (A1).

> so where the fuck do connection demands go to like I fucking said?

2026-09-10 20:08, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> did I already said many times there should be a fucking fava-relay-pools that receives fucking demands for connectivity and handles all that fucking shit???
> …

2026-09-10 20:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent's proposal of a `fava.relays()` accessor with NIP-11 on each relay. `fava-relay-pools` exists; connection demand is held on the relays it hands out, not by the pool itself (A1, A2).

> why did you ignore me and not even mention that? why didnt you separate fava-relay and fava-relay-pools crate fucking asshole

2026-09-10 20:11, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Answering an agent that had kept both jobs in one crate without asking.

> …
> we also need the other nip01 verbs like relay.count, relay.search, etc

2026-09-10 20:15, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Asking what the agent's `RelayReq` and `RelaySend` were. The search part is changed on 2026-09-15 15:06 (below); `Relay::count` was removed on 2026-10-22 with all counting (A14).

> …
> so these relay.req() will... wait? wait for what? this shit doesn't need to wait for fucking anything, it just needs to stream whatever fucking thing the relay sends back, like the fucking events, or signal when the fucking thing eoses or whatever
> …

2026-09-10 20:21, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Reacting to the word "waiting" in an agent's description of `RelayReq` (`Pending`, `Active`, `Closed { message }` and an `eose` flag) and `RelaySend` ("one EVENT waiting for the relay's `OK`"); the user's answer is about `relay.req`. fava2's REQ phases are `Pending`, `Active` and `Closed`, with an `eosed` flag (A11, A29). That a REQ streams the relay's events is changed on 2026-09-14 (below): events go only to fava-events.

> …
> No req_as. The use of the account is just in case a relay demands auth so we may auth with that account
> …

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (scope, authentication): the account in a relay's identity is only for answering AUTH (A1, A20).

- An agent asked whether a relay's authentication requirement on a REQ runs the app's AUTH policy with the scope's account; the user answered "yes, if a relay issues some authentication requirement because of a req the auth policy is enacted (with the account on the scope as the one the auth policy receives)" (2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`). *Adjacent* (authentication, scope).

> …
> Reusing recent relay checks:
>
> KISS. No support for it at the primitive level. Only outbox router locally supports this in some in-memory state it tracks so it’s not constantly asking for 10002 of people. KISS. We might revisit this decision later but for now just build it in the outbox router.
> …

2026-09-12 09:19, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (routing, scope): relays keep no memory of recent checks (A26). The primitive-level part is changed on 2026-10-28 ([Recent relay checks](#recent-relay-checks)); relays still keep none.

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it
> …

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent that proposed dropping `count()` for lack of an app using it (A14).

Superseded on 2026-10-22, when the user said “complete delete the event counting `count` code from everywhere, like fava, fava-events, etc etc shouldn't support .count({ some filter ... }) -- I don't want to have support for that yet, so delete from docs, specs, readme, structs, code, etc etc etc”. `count` is no longer required.

> I don’t want REQ merging after they’ve been executed!!!! They only get into a single REQ when they are accumulating before they get executed (a few millisecond debounce) I think this is the 5th I say this. Why does this fucking shit keep coming up??! Once a subscription fucking executed IT IS NOT DUCKING REPLACED!!!! MAN YOU LOVE ADDING COMPLEXITY FOR NO REASON!!!!

2026-09-14 12:03, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Answering an agent's fix for EOSE on a REQ that had been merged into after it was sent (A6, A7).

> …
> WHAT????! That’s fucking absurd!!! That makes fucking literally zero sense!!!!

2026-09-14 12:08, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Reacting to an agent's report that the relay specification promised the number of open REQs "SHALL NOT grow".

The user's first proposal, two ways to replace a REQ under its own id once it has its `EOSE`, which would have changed the 2026-09-14 12:03 ruling above. He then chose a different way (below), under which no REQ is replaced (A57 to A60):

> can't we backfill with the new REQ, once it EOSE's we replace it with a full REQ (replace = same ID) but including the full original filter with a limit of 0 (the super small race condition where we might miss an event from the new followed pubkey is acceptable) and once that subscription EOSEs we close the original?
>
> i.e.
>
> liveIds = < a live set of ids Im interested in >, starts with [ a, b, c ]
> sub = fava.subscribe({kinds:[1], "#e": liveIds})
> runs as: REQ id1 { kinds:[1], "#e": [a, b, c] }
>
> liveIds gets added "d"
>
> runs as: REQ id2 { kinds:[1], "#e": [d] }
>
> sends us a bunch of events, and then EOSE.
>
> on EOSE we send
>
> REQ id2 { kinds:[1], "#e": [a, b, c, d], limit: 0 } // id2 = we repeat the same ID which causes the replacement of the subscription id2
> once we receive EOSE (which would be immediate since we ask to receive 0 stored events), we close id1.
>
> or perhaps even simpler would be to, once "d" is added to the filter we can:
>
> 1. replace REQ id1 { kinds:[1], "#e":[a,b,c,d], limit: 0 } (i.e. we add "d" to the filter)
> 2. start id2 with kinds:[1] "#e":[d] to backfill it
> 3. once id2 EOSEs we close it
>
> the fact that we executed on the relay adding a `limit` shouldn't be factored in when finding subscriptions we can group on, otherwise after adding "d", if we add "e" to the "#e" filter we could evaluate that subscription's filter as not possible to group with (because { kinds:[1], authors:[a], limit: 0 } and { kinds:[1], authors:[b] } cannot be merged together)
>
> I'm using "#e" in the example instead of "authors" to make sure that the functionality is not encoded in anything related to "follow" since the issue is not about follows or `author` filter specifically; it's about adding any new item to an array

2026-11-04, Claude Code session; exact UTC message time unavailable. Answering that at a relay's REQ cap each follow added leaves one more small REQ open (A32).

Later the same day, on an agent's third option, additions in a second REQ with the first left as it was:

> so you are proposing a third option where additions go to a second req, so the first req is whatever was in the initial filter; and the second one has whatever is added to the filter; compare that to the backfill where a req for "d" is added and closed the moment that sub2 EOSEs and the original filter is replaced with the full list and the limit:0 -- what was the problem you encounter with that aproach?

And, after being told that the same-id replacement can lose events for existing items on the newest khatru, the choice that holds:

> ok, then we can just close sub2; create a new subscription with the full filter ([a,b,c,d]) with limit:0 -- when it eoses, then we close sub1?

2026-11-04, same session; exact UTC message times unavailable.

Later the same day, what his 2026-09-14 19:16 "I don't want post-EOSE fucking merge" (above) meant. He was asked: "on 2026-09-14 you said 'I don't want post-EOSE fucking merge', and the fold is exactly that. Two REQs that both have their EOSE become one new REQ. Does your fold choice supersede that ruling when a list grows while a subscription is open?" He answered:

> By that I meant that:
>
> sub1: on relay1 kinds:[1], "#e": [1]
> sub2: on relay1 kinds:[1], "#e": [2]
> 5ms elapse since sub1 was started -> gets merged and executes on relay1 as kinds:[1], "#e":[1,2] (subscription id "a")
>
> sub3: on relay1 kinds:[1], "#e": [3]
>
> what I said is that subscription on relay1 with "#e":[1,2] should NOT merge with "#e":[3]; once sub1 and sub2's where grouped in a single REQ, we don't try to merge them with sub3's demand.

2026-11-04, same session; exact UTC message time unavailable (A61).

> …
> If there’s a REQ for a,b that has not been fucking executed and one for a,b,c comes in then a,b + a,b,c = a,b,c!!!! So the fucking req would execute as a single fucking req
> …

2026-09-14 12:11, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Answering an agent that sent a second REQ for `ids: [C]` when a REQ for `ids: [A, B]` existed; the user answered for a first REQ not yet sent (A7).

> No! I fucking told you that the way to know if the new sub needs to be sent is by comparing its values with the compatible existing subscriptions in the relay.
>
> All this fucking shit happens at the relay fucking level. If relay1 already has ids a,b subscribed and a new subscription comes for ids b,c the b,c - a,b = [c] because the subscription as it will execute in the relay is not empty (ie it’s not already covered) it executes as [c] and refcount++ the a,b subscription
>
> This is all independent of the fava-events fucking shit you were supposed to be working on, I don’t know why you are revising all this which belongs to fava-relay stuff
> …

2026-09-14 12:17, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Together with the entry above: before sending, compatible REQs combine; after sending, a new REQ is compared with the compatible ones already open and only the difference is sent (A7, A8).

> fava-relay is fanning-out????!

2026-09-14 14:07, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Reacting to an agent's finding that fava-relay matched each event against its REQ readers.

> that's supposed to fucking happen on fava-events, isn't it ???

2026-09-14 14:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> …
> app says smoething like fava.subscribe(\<filter>)
>
> for the event filling part (i.e. not for the "use these relays in this way, execute these filters in this way, etc ,etc"), that subscription is registered into fava-events to get the backfill of whatever fucking matches the filter on the event store and then registers the observer shit

2026-09-14 14:25, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (events, subscriptions).

> it MUST be removed openspec-propose -- a store is required

2026-09-14 15:18, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Answering an agent that kept relay fan-out for consumers without a store.

> what I want to be able to do is for an app to be able to say "let sub = fava.subscribe(\<filter>)" and be able to know when the subscription has EOSEd or been closed, events are received by the sub observer in some way, but certainly fava-relay mustn't re-relay the events from fava-events. What I want to be able to do is to say "this subscription that I wanted to execute, on what relays did it run, on whast status is it on the different relays (i.e. in some relays it might be in EOSE, on some relays it might be waiting for the relay to come online, etc)
> …

2026-09-14 15:23, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (subscriptions): a subscription's per-relay status comes from its REQs' states (A11). It names "in EOSE" and "waiting for the relay to come online" as statuses of a subscription on a relay, later than the 2026-09-10 18:52 "not a state, that's a flag" (A29).

> …
> the relay sends on the wire, via fava-relay a new event 5 that replaces event id 1 (same coordinate) and a new event with id 6 and event id 7, which deletes event with id 2. They go into events::accept().
> …

2026-09-14 15:43, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent* (events).

> why does fava-relays need to query the store???

2026-09-14 16:38, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. `fava-relay` depends on `fava-events`, not on a store (A12).

> no, fava-relay MUST NOT check signatuer itself, not a fucking chance you moron

2026-09-14 18:29, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Answering an agent that asked whether fava-relay should verify events for readers of `relay.req()` (A12).

> there should be NO readers of relay.req() -- it doesnt send events to consumers -- they go through fava-events always

2026-09-14 18:30, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. This changes the 2026-09-10 20:21 entry: a REQ does not stream events (A12).

> did you write on the spec that relay.req() is not something that consumers use to receive events directly and that events go through fucking fava-events?

2026-09-14 18:30, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> YOU JUST FUCKING LOVE ADDING DOORS TO DO THINGS IN A MILLION DIFFERENT WAYS DONT YOU MOTHERFUCKER?!?!??!?!?!

2026-09-14 18:31, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Answering an agent that kept search results reachable only through a relay handle.

> THERE ARE NO DIRECT CONSUMERS, FUCKING NONE!

2026-09-14 18:35, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Answering an agent that asked whether low-level consumers read events straight from a relay.

> a req stores what the relay sends??? no... that's totally wrong... a REQ should send whatever fucking came in the wire so that fava-events processes it in whatever way it sees fit

2026-09-14 18:47, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Answering an agent's wording that a REQ stores what the relay sends (A12).

> …
> if fava-subscriptions were architected properly with the fucking resource demand thing it would say something like "I need to execute this filter -- what relays do I need?"
>
> and the answer should STREAM such that the subscription thing should discover relays with the appropriate filter such that the subscription starts sending the relay.req(\<rewritten-filter-for-this-relay>)
> …
> I should be able to do stuff like sub.relays[0].status (eosed) or sub.relays[0].filter (to see what was the filter that executed in that relay like kinds:[0], authors:[alice]), or be able to have a way to show if sub.relays[0].eosed === true
>
> this is just DIRECTIONALLLY what I'd like to see...

2026-09-14 19:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (subscriptions, routing): a subscription holds one `relay.req` per relay with that relay's filter. On EOSE it offers both a status value, `status (eosed)`, and a flag, `eosed === true`, per relay of a subscription; with 15:23 it is the user's later word on the 2026-09-10 18:52 "not a state, that's a flag" (A29).

> literally the only thing I don't want... I said like a million times I don't want post-EOSE fucking merge... is that shit seriously not persisted in a fucking of this shit openspecs bullshits?

2026-09-14 19:16, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Answering an agent that described sharing after EOSE (A7).

> fava-subscriptions should also not have any network machinery; it only places a demand to receive routing, as routes come in with the per-route filter, they are placed as demands on each relay.
> …

2026-09-15 10:54, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. *Adjacent* (subscriptions).

> …
> other than that I agree with the each relay (fava-relay) is in charge of managing its demands, and all that.

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. Agreeing with an agent's plan in which each relay holds what is asked of it. Earlier entries (2026-09-09 12:30, 2026-09-10 20:09) put connection demands on the pool; the user did not say whether this changes them (A1, A2).

> ok, that one makes sense, so payload comes in the wire, fava-relay is the one that reads the websocket, right?
> fava-relay must decode the payload to identify what it is (EVENT, NOTICE, AUTH, etc), right? and what youre saying is that in that same decode the event's payload itself should already be decoded and used, right?
> …

2026-09-15 11:58, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. Checking an agent's account of the inbound path (A21).

> …
> fava relay should just send the event to fava-events directly and fava-events is the one that sends it to the event cache store -- I think this could all be simplified too but the part identified on problem 1, regardless of this other stuff, makes sense, we shouldn't be json-decoding the same thing twice
> …

2026-09-15 12:46, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. Problem 1 was decoding each relay message into a generic JSON tree and then again into an event (A21).

> …
> or it could simply be Events::accept(event, source)
>
> "delete fava-relay-pools" -- why? relay pool should be a separate concern, send a sonnet agent to look at how NDK separates NDKRelay and NDKPool to separate the concerns -- fava-relay::RelayPool shouldn't exist.
> …

2026-09-15 13:23, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. Answering an agent's plan that kept a delivery wrapper and deleted `fava-relay-pools`. Incoming events enter through `Events::accept` with their source (A12); the pool is its own crate (A1).

> why would nip-11 be something relaypool owns? its obviously something about an individual relay, not a relaypool

2026-09-15 14:40, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. Answering an agent that gave NIP-11 retrieval to the pool (A17).

> completely remove from everything anything related to nip-50 search; it's too early to support that
> …

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. This changes the 2026-09-10 20:15 entry: no `relay.search` (A27).

- An agent asked whether to keep separate read connections per `(relay URL, required account)`, recommending yes; the user answered "yes" (2026-09-18 10:14, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`). This settled the 2026-08-31 10:32 idea (A1); the user reversed it on 2026-11-02: one connection per relay URL, unattributed until it authenticates ([Authentication](authentication.md) A11 to A13, which quote his words).

> I think this is wrong; I think it should be unattributed until someone logs in on that connection
>
> …
>
> we end up with sub1, sub2 running on socket1 and pub2 and sub3 on socket2
>
> the other possibility would be to authenticate socket1, alice's sub1 remains running but if alice tries to start any new activity on relay1 she would not find any relay with (relay1, alice) nor (relay1, unauthed) so it would create a new (relay, unauthed) connection.

2026-11-02 09:17 and 09:41, Claude Code session `58f13296-a5d0-471a-b537-0b93a8c45981`. Reverses the 2026-09-18 10:14 "yes" above. Asked which possibility, he
answered "option 2; simpler wins"; asked what triggers the authentication: "whatever is simpler; the
idea is that it remains as (relay, unauth) until the socket becomes authenticated (not before)". The
full words are in [Authentication](authentication.md).

> …
> why? why would individual events have any type of routing exception? that should be completely irrelevant -- dig deep on this

2026-09-24 08:05, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`. Reacting to two audit findings the user quoted: replies and reactions are not routed to the author's read relay, and a stranger's relay list can point routing at local addresses. The question about "routing exception" for individual events answers the first, which is routing's; the second is decided at 08:17.

> * I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space -- update pad
> …

2026-09-24 08:17, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`. This changes the 2026-08-12 20:34 idea: fava2 does not filter local relay addresses (A26).

> "remove the unused notice stream" means that apps wouldn't be able to see NOTICE that relays send? that shouldn't be done, this is something we need to provide as a feature.
>
> do send a subagent to work on the transport issue.
>
> for the othre three proposed ones give me a more in depth explanation, a few paragraphs and/or code samples would suffice, but a single one-liner is not enough to understand what youre proposing.

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
An agent proposed deleting the NOTICE stream and correcting unreadable-text handling in the
WebSocket transport. The user rejected the deletion and authorized the transport correction:
unreadable text is skipped while the same socket session continues. The remaining proposals are
not authorized for implementation by this message.

> > Observe forged-event totals through Relay
>
> yes, $simplify this -- makes sense. Dont' say it as "forged", the term should be invalid_events()

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
The user approved moving the relay-wide observation from `Req` to `Relay`, and named it
`invalid_events()`. Changed on 2026-10-10: the receiver that accepts relay input decides any
checks before it enters fava-events; fava-events neither verifies it nor returns rejection results to count.
Changed on 2026-10-26: `fava-events` verifies relay-shown events and `fava-relay` does not
([fava-events](events.md) A52); how a failure reaches the relay's count is not yet built.

> whether a relay eose's before the cache serves the event it had it doesn't matter, an event comes in from some source, most likely the cache since it would be way faster, if the relay sends a different event with a higher created_at on the same coordinate then a replaced event is issued to the observer. This is pretty obvious; there is no "composed read finish" -- events are just streamed into the observer as they arrive.

2026-10-09 21:05 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([fava-subscriptions](subscriptions.md)
carries the same message). A relay's own EOSE flag (A11, A29) reports protocol progress, not
completion of an observer. There is no additional composed completion gate waiting for matching,
cache or app consumption; the observer keeps receiving source observations.

### Peeking at connections, subscriptions and known relays

> things I thing we should be able to peek
>
> * total events in event store
> * total connections and subscriptions
> * total known relays
>
> we don't need live values if it's hard or has perfromance implications

2026-11-02. On 2026-11-06 an agent asked "subscriptions: REQs on the wire, app-opened, or both?"
and "known relays: only relays fava created a connection for, or also those in cached relay
lists?". He answered:

> 1. both, depends on the context
> 2. 1

The second answer picks the first option. The REQs on the wire and the relays created are this
crate's (A64); the app-opened count is [fava-observations](observations.md), and the event total
[fava-event-store](event-store.md).

### Requested, not met by master

The user decided these; master does not do them.

- No "Present" in relay document naming: ""Present" imagine calling it "present" ffs! … just
  fucking show the document if it's fucking there" (2026-09-10 18:52). Met: the transport answers
  a fetch with `Option<JsonValue>`, `None` when the relay serves no document (A17).
- Under-validate: "Don’t over-validate and artificially limit shit. Rather under validate than
  over validate. Always" (2026-09-02 05:12), and of AUTH sent to the wrong socket, "this should
  simply not have any protection whatsoever" (2026-09-02 22:21). Firm as a rule (under-validate, no protection around AUTH); hedged as applied to the AUTH-event check, which neither message names. Met: master writes the
  AUTH event the signer returns as given (A20).
- The relay's AUTH code had a challenge-replacement guard and a private field named
  `generation`, against the user's ban on that word (2026-08-31 21:26, firm) and the same
  under-validate rule (firm as a rule; hedged as applied). Both are gone; see
  [Authentication](authentication.md#requested-not-met-by-master), which owns them.
> update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Adjacent (fava-events): document its nonblocking handoff in the assembly. fava-relay still
invokes its ordinary record callback inline; the target callback hands work to the fava-events owner
instead of running cache reads and observation processing on fava-relay's message loop. This does not
promise that an arbitrary user-supplied callback is nonblocking or change fava-relay's input checks.

### Inspecting the pool

> we also need a way to see the state of the relay pool and inspect that kind of stuff

2026-10-28, current conversation; exact session and UTC message time unavailable. Said of the e2e
REPL ([e2e-apps](e2e-apps.md) A74); A39 is the library side.

### Why a relay did not connect

> do we currently have any way to check what's the per-relay status of the subscription? ... or if we're still waiting to connect to a relay or whatever?

2026-10-28, current conversation; exact session and UTC message time unavailable. An agent offered
to keep the last connect error on `Relay` next to `connected()`; the user answered:

> yes, keep the reason it didnt connect I guess

2026-10-28, same conversation. Adjacent: a REQ has no connecting state ("there is no \"connecting\"
state for REQ", 2026-09-10), so the reason lives on `Relay`, not on the REQ (A41).

### The relay pool on the status bar

> do we have any widget that shows relays in the pool? I would like it mounted to it shows in the status bar whatever relays we have in the pool and something like [connected-indicator] x [connecting-indicator] y...." and whatever other states

2026-11-03, Claude Code session; exact UTC message time unavailable. Said of the e2e REPL
([e2e-apps](e2e-apps.md) A101). An agent proposed four connection states on `Relay`; the user
answered:

> yes, that's good, and update the init.fava to have that defined so it's always showing

He then asked "so it means "disconnected"?" and said yes to naming the resting state
`Disconnected` rather than `Idle` (A51).

### Relay registry extraction

> complete work of removing relay registry inside fava. Start by propsing a README.md for that crate per $write-readme

2026-10-23, current Codex conversation; exact UTC message time unavailable. The user requested
the fava-relay-pools consumer contract before implementation and independent responsibility,
logic and consumer-value review before completion.

### Recent relay checks

> I don't think it should be fava-relay directing that
>
> it might be fava-subscriptions. Might.
> …

2026-10-28 13:38, Claude Code session `e04fdd86-f6a6-4458-91a2-52ebb55e603a`. *Adjacent*
([fava-subscriptions](subscriptions.md#reusing-recent-relay-checks), where the whole message is
quoted). Said of a subscription that asks a relay only if it was not asked within some time. The
checks are fava-subscriptions' (its A38–A43); a relay keeps none (A26), and covering a new REQ
with open ones stays its job (A8).

Known gap, future fava-relay behaviour (the user, 2026-10-29: "that's a bug that we should fix at
the fava-relay level, but we'll do that later ... basically if a fava-relay will send a
subscription with items in a filter that exceed its limit it should split it in multiple REQs,
for fava-subscriptions this will happen transparently"). A relay that caps a filter's authors and
answers part of them still ends with EOSE, so fava-subscriptions records every author as checked.
fava-relay should split a REQ whose filter exceeds the relay's limit into several REQs. Not
implemented; tracked as `fava2/fava-relay-splits-reqs-whose-filter`.

### The conversation of a request

> the fava-relay ReqProgress::oldest_created_at is a hack specific for this particular case

2026-11-02, Claude Code session (exact id and UTC time unavailable). Said of A44's
previous form. It is removed, and the wire's per-request conversation (event frames, `EOSE`,
`CLOSED`) reaches the consumer per relay instead (A44, A45).

> don't call it on_frame -- call it on_event_seen() which provides the event id and the relay it was seen on

2026-11-02, same session. The user's name for the per-frame callback ([fava-subscriptions](subscriptions.md) A45).

> let's KISS; no special treatment for late joiners; they get EOSE immediately

2026-11-02, same session. A request that joins a relay subscription already past its `EOSE` hears
it at once and sees only the frames after it joined (A46).

> fava-feed should proviade a "don't group me with other subsciptions" and that's it, something like subscribe(....).groupable(false) -- so fava-feed is never "late-joining"

2026-11-02, same session. A request that is not groupable has a `REQ` of its own (A47).

> IF A CALLBACK BLOCKS FOREVER THE DEV SHOULD FUCKING FIX THE CALLBACK

2026-11-02, same session, as relayed by the coordinating session. No guard against a callback that
blocks (A49).

> no more questions; any gaps solve them and implement, cleanly and completely and comprehensively ... don't let bikeshedding creep in, use common sense

2026-11-02, same session. Gaps in this work are decided by the agent and recorded as assumptions.

### Raw traffic callbacks on an existing connection

> do we have the api to attach an "on_traffic" to a relay after the fact? like once the relay is already connected?

> so we pay a small penalty for something that would seldom be used; not qcceptable

> I dont want either relay, transport or websocket-transport crates to "buffer" the traffic; they should literally just call a callback with "this was sent/received to/from relay x" -- why are you overcomplicating things?

> can't fava-relay just give me an acessor to get the underlying transport instead of fava-relay mediating things?

> when there's no on_traffic installed then this will have no impact, right?

2026-11-04, Codex session `01a1a6bd-386e-72e0-8bba-2ddb32827aaa`; exact UTC message
times unavailable. The agent distinguished the shared connection factory from its opened
connections and proposed exposing the connection. After the agent stated that unmonitored
message handling must do no monitoring work, the user authorized implementation: "go ahead
meaning implement".

> of fundamnetal importance is that what I see on the repl is of the eact ordering as it's happening on the wire, and that nothing comes out of order, or is missing -- what would be the best way of doing this?

2026-11-04, same session; exact UTC message time unavailable. The transport supplies raw
observations; the REPL owns their ordered retention and display ([e2e-apps](e2e-apps.md) A105).

### The debounce length is set at setup

> I want to make it possible to change the configuration of how to merge subscriptions, right now it uses 5ms; I want it to be possible to change that to any value so that I can experiment with it on the repl manually (like changing it to any large number so I can play with it)

2026-11-04, Claude Code session. After an agent began a runtime setter, the user corrected it:

> this setting could just be provided at fava builder or something; I don't need to change it beyond setup!() use -- whatever is simplest; I don't need anything complex -- KISS

The length is chosen once, at setup (A62).

### Crate-level BDD for request sharing

> so what I want to have is intra-crate bdd tests that test this behavior:
>
> * when a subscription is sent to relay1 with something like kinds:[1], authors:[alice] and 1ms later, to the same relay it gets kinds:[1], authors:[bob] -- it should aggregate as one subscription with kinds:[1],authors:[alice,bob]
> * when the alice part of the subscription is alice_sub.close() the subscription for authors:[alice,bob] remains active on the relay, new events from alice make it through to the subscriber even though it called .close(), once the bob observer bob_sub.close() the [alice,bob] subscription is closed on the relay for real.
> * when the filter includes a limit is not grouped, i.e. kimds:[1], authors:[alice], limit:10 and kinds:[1],authors:[bob], limit:10 doesn't merge into one subscription, i.e. a subscription that inclues `limit`

2026-11-09, Codex session `01a1bfe2-05e1-7f43-96de-4f4dfe7d6518`; exact UTC message time
unavailable. When an agent placed the second story under `fava`, the user corrected the placement:

> why n ot a bdd test on fava-relay? isn't all this behaviors of fava-relay? I don't want fava crate to absorb all behaviors that should exist in their specific crates

Quoting the agent's statement that `fava-relay` could not prove continued delivery to Alice's
`fava::Subscription`, the user narrowed the scenario:

> then just don't test that part

2026-11-09, same session; exact UTC message times unavailable. This removes the observation-delivery
assertion from the requested scenarios. An agent then showed three Gherkin scenarios in
`fava-relay`: requests queued 1 ms apart within a 5 ms debounce produce one Alice/Bob REQ;
releasing Alice preserves its ID and filters without CLOSE or replacement, then releasing Bob
closes it; distinct-author `limit:10` requests remain separate. Release was explained as dropping
the request handle, without adding `.close()`. The user approved:

> sounds good to me

2026-11-09, same session; exact UTC message time unavailable. The approved scenarios exercise A6–A9
through the `fava-relay` public API. The user then authorized implementation: "implement".
Executable coverage is described in [Verification](verification.md) A18.

### Narrower filters do not merge into broader unconstrained filters

> "Absorb strictly contained unwritten pending REQs during the 5 ms debounce window so {kinds:[1], authors:[a]} followed by {kinds:[1]} sends one REQ instead of two (no live-REQ regrouping)."
>
> that's incorrect; those two REQs shouldn't merge into one. (otherwise the one that asked for kinds:1 of author a will potentially get less events than it expected

2026-12-01, current conversation; exact UTC message time unavailable. Answering an agent's proposal
to absorb unwritten pending REQs into a subsequently arriving broader filter. Even without an
explicit `limit`, relays enforce default result limits on `{kinds:[1]}`, which can starve
`{kinds:[1], authors:[a]}` of author `a`'s events. Narrows the 2026-08-17 `"= or a superset"` rule
(A7, A8, A31).

### Build-time auth policies in the strict bottom-up DAG

- On 2026-12-03 10:06 UTC, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`, answering an
  agent's options to break the `Fava`–router ownership cycle, the user selected Option B (strict
  bottom-up runtime DAG with `AuthContext` below `fava-relay-pools`; *Adjacent*: [fava](fava.md)
  A58, [Authentication](authentication.md) A1). Answered by A66.

### WebSocket liveness, dial timeout, and app-triggered wake checks

> I think for timing the recommendation is good
> and for scope it would be worth having this dial timeout
>
> some platforms are able to know "I just woke up" so perhaps we can allow apps to call some kind of forced ping or something like that to check if the connections are working or to attempt right now to reconnect? I dont know, but I imagine if I close my laptop for the night and the next morning I open my laptop, an app could have access to see "the computer just woke up" or "the phone just connected to wifi" and the app could tell fava, "bro! I think we're online but we werent a second ago, check your sockets!"

2026-12-03, current session (exact UTC message time unavailable). Confirms `30 s` idle WebSocket
`Ping`, `10 s` `Pong` / inbound-activity timeout, and `20 s` dial timeout in
`fava-transport-websocket`, and requests an app-triggered wake/online check (confirmed with Option A
for `Fava::check_connections`). Answered by A67, A68, and [fava](fava.md) A59.

## Assumptions

- A69. **Shared wire framing in `fava-primitives::wire` and `RelayMessage::Ok.message: String`
  (2026-12-03; updates A21, A23).** `fava-relay::wire` re-exports `ClientMessage`, `RelayMessage`,
  and `WireError` from `fava_primitives::wire` ([fava-primitives](primitives.md) A25) and delegates
  `encode` and `decode` directly to `fava_primitives::wire::encode_client_message` and
  `fava_primitives::wire::decode_relay_message`, so `fava-relay` and `fava-relay-server` share one
  authoritative NIP-01 wire codec. `RelayMessage::Ok.message` is `String` (clean break from
  `Option<String>`), matching NIP-01's required third field on `OK`. `fava-relay` continues to own
  the client `Transport` contract and outbound single-socket protocol execution.

- A68. **App-triggered wake / connectivity check (2026-12-03; built; Option A confirmed).**
  - `fava-relay::TransportConnection::check_liveness(&self) {}` adds a synchronous, non-blocking
    probe hook with a default no-op implementation. `fava-transport-websocket` implements it to
    trigger an immediate WebSocket `Ping` (idempotent while a probe is already pending, never
    resetting the existing `10 s` probe deadline), `fava-transport-mock` records probe counts
    (`MockRelay::liveness_checks()` / `MockSession::liveness_checks()`), and `examples/fava-repl`'s
    `Tracked` wrapper forwards it.
  - `fava-relay::Relay::check_connection(&self)` is synchronous and non-blocking:
    - `Connected`: calls `check_liveness()` on the active `TransportConnection`.
    - `Retrying` or post-drop reconnect wait (`RECONNECT_AFTER_DROP`) with remaining demand:
      cancels the wait immediately via an atomic reconnect-wait state transition, resets
      consecutive `failures = 0`, and dials immediately (if that dial fails, backoff restarts at
      `200 ms`).
    - `Connecting` with an in-flight `Transport::connect` dial: leaves the bounded dial running
      undisturbed and stores no stale wakeup.
    - `Disconnected` (no demand): no-op; creates no connection demand.
    - Ordinary demand wakeups (`request`, `send`, `set_filters`, `Drop`) continue respecting
      exponential backoff unchanged (A4).
  - `fava-relay-pools::FavaRelayPools::check_connections(&self)` iterates `relays.snapshot()`
    lock-free and calls `Relay::check_connection()` on every pooled single-socket `Relay` (covering
    all URLs and concurrent NIP-42 account-split sockets) without creating relays or demand.
  - `fava` exposes `Fava::check_connections(&self)` and UniFFI `Fava.checkConnections()`
    ([fava](fava.md) A59). Platform wake/reachability detection (`NSWorkspace`, `NWPathMonitor`,
    Android `ConnectivityManager`) stays in apps; fava2 does no `SystemTime` polling.

- A67. **Default-on WebSocket liveness (`30 s` / `10 s`), `20 s` dial timeout, and deadlock-free
  teardown (2026-12-03; built; updates A23).**
  - `fava-transport-websocket` bounds `tokio_tungstenite::connect_async` (DNS + TCP + TLS + HTTP
    101 upgrade) with `CONNECT_DEADLINE = 20 s` (matching `DOCUMENT_DEADLINE`), returning
    `TransportError("WebSocket connect timed out")` on expiry so `fava-relay` records
    `connect_error()` and enters `Connection::Retrying`.
  - Every open `fava-transport-websocket` session runs automatic liveness monitoring by default
    with zero runtime feature flags and zero public timeout configuration knobs: after
    `IDLE_PING_INTERVAL = 30 s` without an inbound non-Close WebSocket frame (`Text`, `Binary`,
    `Ping`, `Pong`, or raw `Frame`, including unreadable/unhandled text), the reader task arms
    `PONG_TIMEOUT = 10 s` and signals the writer task to send `Message::Ping(Default::default())`.
    Because the `10 s` deadline starts at probe initiation, it bounds both writing the `Ping` frame
    (including stalled TCP writes) and waiting for any inbound non-Close frame. Any inbound
    non-Close frame resets the `30 s` idle timer and clears any pending probe; an immediate `Ping`
    write error stops the session right away; expiring the `10 s` probe deadline stops the session
    with `TransportError("WebSocket liveness timeout")`.
  - Outbound `Ping` and inbound `Ping`/`Pong` frames are excluded from `on_traffic` (A63). Switching
    `on_traffic` between plain and monitored loops preserves active liveness deadlines, finishes
    any in-flight `Sink::send` (`Text` or `Ping`) cleanly, and preserves any buffered decoded
    `RelayMessage` waiting on `incoming`.
  - On every terminal read event (`Message::Close`, stream `Err`, stream EOF, or liveness timeout),
    `read_loop` calls `session.stop()` before non-blocking `incoming.try_send(err)`, and normal
    frame delivery selects `control.changed()` and liveness deadlines alongside `incoming.reserve()`
    so a full 32-slot `incoming` channel cannot deadlock session shutdown or observer switching.

- A66. **Build-time auth policies on `FavaRelayPoolsBuilder` (2026-12-03; built;
  amends A65).** `FavaRelayPoolsBuilder::auth_policies(policies: impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>) -> Self`
  sets the pool's immutable NIP-42 policy chain before `build(input)` (matching
  `RelayBuilder::auth_policies`, A65; default empty chain). `FavaRelayPools::install_auth_policies`
  and its internal `Mutex` are removed, so every `Relay` created by the pool inherits the same
  immutable policy chain from construction ([fava](fava.md) A58).

- A63. **Raw traffic is a connection callback (2026-11-04, approved agent design).**
  `Relay::transport()` exposes the active `Arc<dyn TransportConnection>`, or `None` when
  disconnected. This handle owns write/close duties and
  runtime `on_traffic(Some(callback))` / `on_traffic(None)` installation. `Transport` remains
  the shared factory. The connection calls the borrowed callback synchronously for raw
  `Sending`, local `Sent` or `SendFailed`, and `Received` observations, together with its borrowed
  relay URL. Received text is
  reported before decoding, including malformed and unknown messages. `Sending` is an attempt,
  not proof of relay receipt; `Sent` means local write completion. No traffic history, queues,
  copies or sequence counters are retained by `fava-relay` or `fava-transport-websocket`.
  The monitored connection serializes callbacks in local observation order. This is Nostr text
  message capture, not physical packet order or a claim to observe library-generated WebSocket
  control frames. Registration is connection-scoped; an old handle cannot monitor a replacement
  connection after reconnect. Installation/removal uses the existing connection-control wakeup,
  switching the same socket between plain and monitored execution. Ordinary message handling
  has no monitoring check, callback, copying, formatting, counter or queue operation. Pending
  writes keep their progress during switching. The asynchronous installation returns after both
  directions are active; removal returns after both directions stop calling the callback.

- A38. **Relay pool extraction and multi-`Relay` pooling per URL (2026-10-23 agent proposal;
  reconciled 2026-12-02).** `fava-relay-pools` owns
  `FavaRelayPools::builder(Arc<dyn fava_relay::Transport>)`, whose `.req_debounce(Duration)` is A62's
  and whose `.build(EventInput)` `FavaBuilder::build` calls, and
  `FavaRelayPools::relay(RelayUrl, Option<PublicKey>) -> fava_relay::Relay`. Clones share one
  per-URL pool (`BTreeMap<RelayUrl, Vec<Relay>>`). Unauthenticated lookups for equal canonical URLs
  share one unattributed single-socket `Relay` regardless of account; `relay(url, account)` selects
  `ExactAccount` → `Unattributed` → a newly created unauthenticated `Relay` via
  `Relay::account_match(account)`. Distinct URLs create distinct handles. The pool previously used
  an eager `(URL, required account)` key until 2026-11-02, when the user reversed it
  ([Authentication](authentication.md) A11), and a 1:1 `RelayMap` until 2026-12-02, when
  single-socket `Relay` pooling per URL replaced it. On lookup, `FavaRelayPools` prunes redundant
  extra `Relay`s for that URL that are `Connection::Disconnected` and `Relay::is_idle()`, while
  always retaining at least one `Relay` per known URL so identity is preserved across idle periods.
  This is pool selection and identity, not a NIP-42 wire/policy implementation or a connection-demand
  policy. `fava` assembles the pool; `fava-relay` owns each returned `Relay`'s single-socket
  connection work, authentication state, and event callback directly. Caller-held relays and work
  can outlive the pool. Lookup runs inside a Tokio runtime because relay creation starts
  `fava-relay`'s task. This replaces A1's assembly-owned registry and resolves A35's ownership split
  without moving connection demand. `Fava::pool()` returns the shared owner; relay lookup is exposed
  only by that owner's `relay` method.

- A37. **Thin restored REQ decision (2026-10-14).** A retained `Relay::request(filters, options)`
  (`ReqOptions`, A44) is the
  relay owner's real read demand. It exposes one live `ReqProgress` with Pending, Active or
  Closed state plus an `eose` fact. The relay rewrites that REQ after reconnect and emits matching
  `EventWithRelays` (the event and this relay) on its ordinary event channel. EOSE changes progress only: it neither
  releases nor completes the request. Dropping the handle releases that demand. `Req::set_filters` plans
  the same demand again for the new filters (A8, A52, A53) and is the only caller-side filter-change door;
  it is a no-op for equal filters. Sharing, covering and the debounce (A6 to A9) are built.

- A1. `fava-relay` is strictly one single-socket relay: one WebSocket connection while it is
  needed, one `Connection` state, one `RelayAuthState` (`Live<RelayAuthState>`), its REQs, sends
  and notices, its AUTH answers, its NIP-11 document, the NIP-01 messages and their codec, and the
  `Transport` contract. A `Relay` never multiplexes multiple sockets. `fava-transport-websocket`
  does the socket I/O and the NIP-11 HTTP fetch. `fava-relay-pools` owns multi-`Relay` pooling per
  canonical `RelayUrl`: `FavaRelayPools::relay(url, account)` selects `ExactAccount` →
  `Unattributed` → a new unauthenticated `Relay` (sharing one unattributed `Relay` across accounts
  until a socket authenticates, [Authentication](authentication.md) A11) and prunes redundant
  disconnected idle extras while keeping at least one `Relay` per known URL. The pool never
  connects or disconnects anything and receives no demand: each `Relay` it returns counts what
  holds it and connects or disconnects itself. A relay's connection handling, REQ sharing, sends,
  AUTH and NIP-11 fetch are separate modules of `fava-relay` (A34); only socket I/O is a separate
  crate.
- A2. What holds a relay's connection: a `RelayConnection` from `Relay::connect`, a `Req`, a
  `Notices` stream, and a `send` future that has not settled. When the last holder drops, the
  connection closes; there is no idle timer. The word "demand" is not in the public API.
- A3. Connecting starts when the first holder appears and runs in the background: `req`,
  `send` and `notices` return at once, and what they ask waits for the connection.
- A4. A relay reconnects while anything holds it, as one loop per connection however many
  operations wait: after an open connection drops it waits 100 ms before connecting again; after
  failed attempts it waits 200 ms, then 400 ms, doubling up to 5 min; a success resets the count,
  and an explicit `Relay::check_connection()` during a reconnect wait cancels the wait and resets
  the failure count to 0 (A68; ordinary demand wakeups preserve backoff unchanged).
  The 5 min cap is the agent's number (the user: "whatever is easiest"); at 5 s a dead relay was
  redialed about 17,000 times a day. The relay never gives up on a relay that stays unreachable
  while held: giving up is the holder dropping its demand ([fava-publications](publications.md) A12
  for a send's destination). Backoff is not observable.
- A5. On every new connection the relay writes again each relay subscription already sent, with
  the same id and filters, and every send still waiting for its answer. A
  relay subscription still pending is written once its deadline has passed.
- A6. New relay subscriptions wait up to 5 ms before being written (A62 sets another length). The deadline is set by the
  first pending relay subscription and later REQs do not extend it. The 5 ms is the agent's number; the user's words are "a few
  millisecond debounce".
- A7. While relay subscriptions are pending, a new filter joins a pending filter that is equal to
  it or differs only in the values of one set field (`ids`, `authors`, `kinds`, or one
  single-letter tag); the values are unioned. A filter with `limit` joins only an equal filter.
  Anything else becomes another pending relay subscription — in particular, a pending narrower
  filter such as `{kinds:[1], authors:[a]}` is NOT absorbed into a later broader filter such as
  `{kinds:[1]}` (user ruling, 2026-12-01). Each relay subscription is written as
  its own `REQ` message under its own id. Once written, a relay subscription is never
  merged, narrowed, widened or replaced.
- A8. A new REQ's filter is matched against the relay's coverable subscriptions (sent or pending,
  held, nonexclusive, and not closed) through an ordered posting index (`candidates.rs`) partitioned
  by `(since, until)` and each open filter's first present typed field (with a direct fieldless
  posting per time window and an exact index for `limit` filters), rather than scanning every
  subscription. `cover.rs` defines the coverage relation once: one covers all of it when every
  field it constrains (`ids`, `authors`, `kinds`, each single-letter tag) is constrained by the new
  filter to a subset of its values, so `kinds:[1]` covers `kinds:[1], authors:[a]` and
  `kinds:[0,1], authors:[a,b]` covers `kinds:[1], authors:[a]`. **Open follow-up (2026-12-01):**
  On 2026-12-01 the user ruled that `{kinds:[1], authors:[a]}` and `{kinds:[1]}` must not merge
  into one REQ because `{kinds:[1]}` can return fewer events for author `a` (under relay default
  limits). Existing reverse-order covering in `cover::covers` does
  exactly that when `{kinds:[1]}` arrives first (pending or open) and `{kinds:[1], authors:[a]}`
  arrives second; reconciling `cover::covers` against the 2026-12-01 ruling is an open follow-up.
  It covers part of it when exactly one such field overlaps only partly and the rest are subsets;
  the shared values of that field are removed from the new filter in `(numeric subscription id,
  filter position)` order, reading canonical filters only when subtracting. The REQ holds a
  reference to each covering relay subscription. What remains is joined to a pending relay
  subscription via an exact and one-present-field-elided absorption index (A7) or becomes a new
  one; if nothing remains, nothing is written. `since` and `until` must be equal, as the user said
  of time windows ("if a filter has since/until that doesn't precisely match the other filter we're
  comparing against, we determine that's not a match", 2026-08-15 11:07, fava); a filter with
  `limit` is covered only by an equal filter. See A31.
- A9. A relay subscription stays open while any REQ references it and is `CLOSE`d when the last
  one drops. One never exposed on the current connection (including a selected but unstarted REQ
  cancelled at the writer boundary) is removed without a message. Events a relay subscription
  delivered before a REQ referenced it are in the cache, which is
  [fava-subscriptions](subscriptions.md)' to read. Acquire-before-release holds on the wire too
  (2026-11-04 agent decision; refined for incremental admission): when an exposed subscription
  transitions to owing a `CLOSE` (no holders and no live fold), it captures its admission time as
  the active first-write batch deadline (or the current time when no batch is active) and keeps
  that captured timestamp regardless of later batch rollovers or cancellations. When a demand
  replaces an exposed subscription via `set_filters`, an explicit replacement handoff blocks that
  old subscription's `CLOSE` until every still-unwritten replacement `REQ` in the new plan
  completes on the current connection (retargeted if the demand replans again, and ended if the
  demand drops), so a `Req` that moves to a new subscription never leaves the relay without one.
- A10. The relay mints subscription ids: `fava-<n>`,
  from one counter per `Relay`.
- A11. A REQ's progress is `ReqProgress { state, eose }`. `state` is `ReqState::Pending` (its
  relay subscription is not written on the current connection), `Active` (written), or
  `Closed(message)` (the relay closed it on the current connection; not terminal, A48). `eose`
  is true when the relay subscription has sent `EOSE` on the current connection; both reset on
  every reconnect. The relay derives both from the relay subscription the REQ holds, so a reader
  that arrives late reads the same value. `Pending` and `Active` are the user's words
  (2026-09-10 18:52); the other names are the agent's. See A29.
- A12. A `Req` yields no events. Each event the relay sends on a relay subscription goes through
  that subscription's ordered pipeline to `FavaEvents::accept(events, Source::Relay(url))`, once per
  relay subscription however many REQs hold it, in batches of up to 30 events already queued. An
  app that reads a REQ's `eosed` or `Closed` has already received every event the relay sent
  before it, delivered or rejected (A43). A request's callbacks report the same frames in the
  same order (A44, A45). `fava-relay`
  depends on `fava-events` and reads no store. The relay-facing receiver is responsible for any
  checks it decides are needed before handing an event to fava-events; the user illustrated, but did not
  lock, this placement as "somewhere around the fava-relay crate or something".
- A13. Each connection gets an internal number. An `EOSE` or `CLOSED` from an earlier connection is
  ignored; events from it are still accepted. The number is not exposed on `Relay` or on
  `AuthenticationChallenge` (there is no `attempt` or `generation` field;
  [Authentication](authentication.md) A5, A9).
- A14. Removed on 2026-10-22: a relay has no `count` and sends no NIP-45 `COUNT`.
- A15. The reply timeout for sends is 30 s from the moment the message is written; it is
  a constant, not settable.
- A16. `Relay::send(event, account)` (taking `account: Option<PublicKey>` for NIP-42) resolves only on
  the relay's `OK`: `Some(SendOutcome::Accepted { message })` or
  `Some(SendOutcome::Refused { message })`, with the relay's message. It gives `None` only when a
  released or otherwise discarded send's answer sender drops without an answer having arrived.
  Its `progress()` reports each actual connection attempt while that send is
  held; it does not decide when a caller stops holding it. The event is written again after a
  reconnect and after no answer within the reply timeout (except while parked on `auth-required:`,
  which has no deadline, [Authentication](authentication.md) A16), for as long as the future is
  held; dropping the future stops it. **Agent implementation assumption (2026-10-14):**
  `Send::release()` stops those reconnects and writes but keeps an optional answer from the
  current connection; it does not keep a connection open. Two sends of
  one event are two sends, including independent progress counts when their wire work is shared.
  `fava-publications` sends on the URL's relay like any other work, passing the publishing
  session's `Option<PublicKey>`; which account answers `AUTH` for a send is
  [Authentication](authentication.md)'s.
- A17. `Relay::nip11()` is a live `Option<Result<RelayDocument, String>>`: `None` while first
  fetched, the document (`fields` as sent and `self_key`, the relay's `self` key when it parses),
  or why there is none ("relay serves no NIP-11 document", or the fetch error). It is fetched the
  first time anyone asks, without connecting, and again on every connection that opens after it
  was asked; there is
  no timer. A later fetch that fails keeps the document already fetched. The transport answers a
  fetch with `Option<JsonValue>`; `None` means the relay serves no document.
- A18. Apps can observe relay `NOTICE` messages, as the user required on 2026-10-07.
  `Relay::notices()` streams their text from then on. A `NOTICE` leaves the connection open.
- A19. `Relay::connection()` (A51; it was a live `bool`, `connected()`) is `Connection::Connected`
  while the socket is open: it is how anything learns the connection was reset.
  `Relay::authentication()` exposes the single socket's live NIP-42 authentication state as
  `Live<RelayAuthState>` (`Unauthenticated`, `Requested`, `Authenticating(PublicKey)`,
  `Authenticated(PublicKey)`, `Rejected(String)`), starting `Unauthenticated`, driven by
  `fava-relay`'s NIP-42 state machine, and resetting to `Unauthenticated` on every transport
  disconnect ([Authentication](authentication.md) A18).
  `Relay::account_match(Option<PublicKey>) -> RelayAccountMatch` (`ExactAccount`, `Unattributed`,
  `Incompatible`) and `Relay::is_idle() -> bool` let `fava-relay-pools` delegate attribution and
  idle checks to the owning `Relay`. There is no public connection number on a `Relay`.
- A20. NIP-42 is built in `fava-relay` and `fava-relay-pools`. Each `fava-relay::Relay` owns
  strictly one socket, configured with `RelayBuilder::auth_policies(...)` (empty by default, which
  declines; supplied by `FavaRelayPoolsBuilder::auth_policies(...)` for pooled relays). It starts
  `Unauthenticated` and stays unattributed until it authenticates. Operations attach optional acting
  account via `Relay::send(event, account)` and `ReqOptions::with_account(account)` (never a
  signer; `AuthenticationPolicy` obtains the signer). When a socket receives
  `RelayMessage::Auth { challenge }` (proactively or alongside `auth-required:` on `CLOSED` / `OK
  false`), `fava-relay` evaluates its ordered policy chain, signs the kind `22242` event through
  `fava-signer` and writes `ClientMessage::Auth(event)` verbatim with no re-verification (the user's
  under-validate rule, [Requested, not met by master](#requested-not-met-by-master)). When that
  socket authenticates in place as Bob (`Authenticating(bob)` → `Authenticated(bob)`), every open
  relay subscription and waiting send on that `Relay` is written again, REQs of other accounts
  already on it keep running, Bob's subsequent `FavaRelayPools::relay(url, Some(bob))` lookups reuse
  it (`ExactAccount`), and other accounts' (or anonymous) new lookups find no matching or
  unattributed `Relay` and cause `FavaRelayPools` to spawn a fresh unauthenticated `Relay` for that
  URL. Work as account X selects `ExactAccount` → `Unattributed` → a new unauthenticated `Relay`
  (2026-11-02 in-place attribution, [Authentication](authentication.md) A11 to A13). The rest of
  `AUTH` is [Authentication](authentication.md)'s.
- A21. Each text message from a relay is decoded once, by the transport, with `fava_relay::decode`;
  an `EVENT`'s event is parsed straight from its raw JSON, and `["AUTH", "<challenge>"]` decodes to
  `RelayMessage::Auth { challenge }` (while `ClientMessage::Auth(Event)` encodes as
  `["AUTH", <event>]`). A message of a type fava does not handle decodes to nothing and is skipped.
  Text that fails decoding is also skipped; it does not end the socket session or become a transport
  error. The relay routes each message to what it answers: by subscription id, by event id for `OK`
  (including `AUTH` `OK` answers), and by type for `AUTH` and `NOTICE`. A `CLOSED` or `OK false`
  message asks for authentication when the text before its first `:` is exactly `auth-required`.
- A22. A relay's own queues (messages to write, each subscription's pipeline, notices) are
  unbounded. The WebSocket adapter passes messages through channels of 32 between the socket tasks
  and the relay, which slows a busy relay rather than dropping anything.
- A23. `Transport` has `connect(url)`, giving a `TransportSession` whose writer resolves only
  after the socket write, whose `close` stops the socket's tasks, and whose `check_liveness()`
  prompts an immediate liveness probe (default no-op, A68), and `document(url)`.
  `WebSocketTransport` bounds `connect(url)` with a 20 s dial deadline (`CONNECT_DEADLINE`),
  monitors open sessions by default with a 30 s idle WebSocket `Ping` and 10 s `Pong`/inbound
  deadline bounding the `Ping` write (A67), and fetches NIP-11 over HTTP(S) with `Accept:
  application/nostr+json` and a 20 s deadline, with no body size limit (the user: "Don’t
  over-validate and artificially limit shit"); a 404 means no document.
  A WebSocket close, socket read error, ended stream, or liveness timeout ends the session with a
  transport error (stopping the session before non-blocking `incoming` delivery).
  `fava-transport-mock` is the test transport.
- A25. Relays are named by `fava_primitives::RelayUrl` everywhere; there is no separate type for relays
  read from and relays written to.
- A26. A relay does not filter local or private addresses, has no blocklist gate, keeps no score
  or ranking, and keeps no memory of recent checks.
- A27. fava2 has no NIP-50 search (a filter's `search` field is dropped when a REQ is
  written), no negentropy (NIP-77 messages are ignored), and does not read a relay's
  `supported_nips`.
- A28. `relay.req([])` opens a relay subscription of its own with no filters.
- A29. A relay's EOSE is a flag, not a state. On 2026-09-10 18:52 the user said "that's not a
  state, that's a flag on the query" and called an unsent REQ "pending". His later sketches
  (2026-09-14 15:23, 19:09, the latter "DIRECTIONALLLY") name "in EOSE" and offer `eosed: true`
  or `status (eosed)` for a subscription on a relay; they are directional and are read as the same
  flag. `ReqState` and the subscription's `RelayReply` both carry `eosed` beside the phase or
  status (A11).
- A30. A relay is never given up on while something holds it, and a held send is rewritten without
  limit (A4, A16); the user said otherwise
  ([Requested, not met by master](#requested-not-met-by-master)). How long "a while" is was never
  said.
- A31. Coverage was originally built as set containment, from the user's "= or a superset"
  (2026-08-17 20:27); the partial case is his "b,c - a,b = [c]" (2026-09-14 12:17). The
  `since`/`until` rule is his (2026-08-15 11:07); the `limit` rule is the agent's (a covering REQ
  may have left events out at its limit). On 2026-12-01 the user rejected merging
  `{kinds:[1], authors:[a]}` into `{kinds:[1]}` for the same event-starvation reason; see the open
  follow-up in A8 for existing reverse-order covering in `crates/fava-relay/src/cover.rs`.
- A32. Open: what a relay does at its subscription limit (NIP-11 `max_subscriptions`, or refusals
  as `NOTICE` or `CLOSED`): hold new REQs pending until a relay subscription closes, or send the
  whole filter as one REQ and close older ones. Neither is built; asked whether to build it now,
  the user answered "Not now" (2026-11-04). Recommendation: hold them
  pending, since the second replaces sent REQs. A growing filter folds back into one REQ once
  its backfill has its `EOSE` (A57), but until then every follow added while the app runs opens
  one more small REQ, and a new `Req` with two uncovered filters opens two (A7), so about 20
  follows added within one `EOSE` round trip reach a 20-REQ cap. This does not block covering:
  a relay at its cap answers the next REQ with `CLOSED`, and the relay keeps that behaviour.
- A34. A relay's networking and its query execution are distinct modules inside `fava-relay`
  (`relay.rs` for the connection, sends, auth and document; `requests.rs` and `cover.rs` for query
  execution), as the user expected: "I would expect the same to hold here" (2026-08-19 09:22).
- A35. **Historical demand-placement question, resolved for this extraction by A38.** The user placed it on the pool (2026-09-09 12:30,
  2026-09-10 20:09; "fava-relay-pools where demands/queries for relay connections can be
  placed", 2026-09-09 21:09); the 2026-09-15 11:27 agreement was to a plan about each relay's REQ
  demands and sharing, and says nothing of the registry. A1 and A2 put connection demand on each
  `Relay`; fava-relay-pools only returns the matching identity.
- A39. **Pool and relay state are readable (2026-10-28, agent decision from the user's "we also
  need a way to see the state of the relay pool and inspect that kind of stuff"; reconciled
  2026-12-02).** `FavaRelayPools::relays()` is a `Live<Arc<[Relay]>>`, a flat live snapshot of
  every single-socket `Relay` currently held by the pool ordered by `(url, creation_order)`
  (replacing `RelayMap`, A40). It republishes when `FavaRelayPools::relay` creates a `Relay` or
  prunes redundant disconnected idle extras (always retaining at least one `Relay` per known URL,
  A38); reading it creates nothing. `FavaRelayPools::open_requests()` is a `Live<usize>` summing
  `Relay::subscriptions().len()` across all pooled `Relay`s without creating demand.
  `Relay::authentication()` is a `Live<RelayAuthState>` (A19). `Relay::subscriptions()` is a
  `Live<Arc<[RelaySubscription]>>`, one `RelaySubscription { id, filters, holders, progress }` per
  REQ on the relay, where `holders` is the number of `Req`s referencing it and `progress` is the
  `ReqProgress` that goes into each holder's (A11, A29, A55). It republishes whenever a REQ opens,
  closes or changes progress, and a REQ leaves it once its `CLOSE` is written. All of these are live
  because connection state, authentication state and demand are live. Reading any of them creates no
  demand and starts no fetch. NIP-11 (reading `nip11()` starts a fetch, A17) and pending sends are
  not part of these values.
- A40. **`RelayMap` replaced by `Arc<[Relay]>` (2026-10-28, user's "ok, I guess it sounds simple
  enough"; superseded 2026-12-02).** `fava_relay_pools::RelayMap` (`BTreeMap<RelayUrl, Relay>`) was
  deleted when `FavaRelayPools` moved from 1:1 per-URL storage to multi-`Relay` pooling per URL and
  `FavaRelayPools::relays()` became `Live<Arc<[Relay]>>` (A38, A39). `fava` does not re-export
  `FavaRelayPools` types.
- A41. **Why a relay did not connect (2026-10-28, user's "yes, keep the reason it didnt connect I
  guess"; agent decisions below).** `Relay::connect_error()` is a `Live<Option<TransportError>>`
  next to `connection()` (A19, A51), reusing the transport's own error type. A failed
  `Transport::connect` sets it, replacing the previous one; an equal error does not republish. A
  connection opening clears it, before `connection()` turns `Connected`. A session ending later
  does not set it, because nothing failed to connect; a failed attempt after that does. It stays
  after the last holder leaves, like `connection()`. An app reading a REQ's `Pending` progress on
  a relay that is not connected reads this to say why it is not connecting; the REQ has no
  connecting state (the relay has, A51).
- A43. **EOSE and CLOSED follow the events before them (2026-10-30, user's "EOSE needs to be seen
  by apps in the right order, yes"; agent design).** `fava-events` delivers on its own worker, so
  a relay's `EVENT`s and the `EOSE` after them take different routes and the `EOSE` could win. The
  rule: an app that reads a REQ's `eosed` (or `Closed`) has already received every event the
  relay sent before that message, delivered to its observers or rejected. `fava-relay` owns the
  message order, so it applies `EOSE` and `CLOSED` through `EventInput::settled`
  (`fava_event_model`): `fava-events` runs the task on its worker after every arrival queued
  before it. `EventInput` pairs that callback with `record`, both from `FavaEvents::input()`, and
  `Relay::new` takes it as its one event argument (`FavaRelayPoolsBuilder::build` passes it on). A task that runs after the connection ended is dropped, as A13
  drops a stale `EOSE`. A REQ whose last holder left is never reused: an equal request that joins
  later gets a new subscription id, so a queued `EOSE` finds nothing to mark. Events still take
  the one path of A12; the callback carries a task, not an event, and nothing polls.

- A44. **A REQ hears its own conversation (2026-11-02, the user's "on_event_seen" and "on_closed -> yes";
  implemented).** `Relay::request(filters, options)` takes `ReqOptions`:
  `groupable` (default `true`, A47) and three optional callbacks, `on_event_seen(&Arc<Event>)`,
  `on_eose()` and `on_closed(&str)`. `ReqProgress` is `{ state, eose }`; the oldest-`created_at`
  field and the code behind it (`note_oldest`, `end_history`, `Request.oldest`, `history_ended`)
  are gone. `fava-relay` records no answers: it hands each frame to the demands that hold the
  subscription and keeps nothing of what they heard. `on_event_seen` runs for every `EVENT` frame
  on the subscription whose event `fava-events` verified and kept or already held, repeats
  included, with that event; it never runs for an invalid, deleted or expired one (A50, which
  replaces "valid or not" and the event id). The callbacks belong to the demand: they follow it through
  `Req::set_filters` and end with the `Req`.
- A45. **Callback order and where each check happens (2026-11-02 agent decision; implemented).**
  All three callbacks run on the `fava-events` worker, so they arrive in one order with the
  event work: `on_event_seen` as the continuation `EventInput::record` carries with its event
  (A50), `on_eose` and `on_closed` through `EventInput::settled` after every event sent before
  the frame, and `on_eose` after the progress reads `eose`. `fava-events` learns nothing about
  requests. No callback runs under a lock of `fava-relay`: the progress is set and the `requests`
  lock released before the callback runs, so a callback can close its request, open another and
  read the progress it was told about. A frame's request must be on the connection it was read
  from: event frames are checked on the reader, when read, so a frame still queued when the
  connection ends is reported; `EOSE` and `CLOSED` are checked again when their task runs (A13).
  A callback that blocks stalls the worker (A49).
- A46. **Late joiners (2026-11-02, the user's "no special treatment for late joiners; they get
  EOSE immediately"; implemented).** A groupable `Req` whose relay subscriptions all already read
  `eose` on the current connection after `request` or `set_filters` planned it (A55) has its
  `on_eose` queued through `settled`, after the lock is released.
  The task carries the connection the subscriptions were written on and, when it runs, checks that
  every subscription the demand holds now has `eose` on it (A60); otherwise it does nothing. The
  joiner sees only the frames that arrive after it joined. A subscription the relay closed is
  never joined: an equal request opens a subscription of its own.
- A47. **Not groupable (2026-11-02, the user's `groupable(false)`; implemented).** A `Req` with
  `groupable: false` gets a subscription id and `REQ` of its own (`Request.exclusive`), joins no
  subscription and no other `Req` joins it, also after `set_filters`. It is never a late joiner.
- A48. **`CLOSED` and `EOSE` repeat per connection (2026-11-02 agent decision).** `Closed` is not
  terminal: a reconnect resets every retained request to `Pending` and writes its `REQ` again,
  `Closed` included, and the request can hear `on_closed` or `on_eose` again. The reset also
  merges: a groupable request whose filters equal an earlier groupable request's (one opened
  with the same filters after the first closed, A46) hands its demands to the earlier one and is
  removed, so one `REQ` per distinct filter set is written after a reconnect.
- A49. **A callback that blocks (the user, 2026-11-02, quoted above).** `fava-relay` adds no
  timeout, no queue and no thread for callbacks; fixing the callback is the dev's job.
- A50. **`on_event_seen` hands the verified event (2026-11-02, the user's "we moved all callbacks
  to the worker, right? should on_event_seen still be: 1. called from fava-relay instad of
  fava-events? 2. be provided solely as the event id instead of the full event? I mean, if
  on_event_seen won't be called until fava-events has processed the event anyway (i.e. we've
  verified it) we can call the on_event_seen afterwards"; agrees with his 2026-07-12 "a forged
  event never reaches anything"; implemented).** Decisions, each an agent decision:
  1. The hook stays in `fava-relay`, which knows requests; `fava-events` learns nothing about
     them. `EventInput::record` takes an optional continuation ([fava-events](events.md) A57).
  2. The reader collects the `on_event_seen` hooks of the demands on the frame's request (the
     connection check of A45 stays there) and passes one continuation; a frame no demand listens
     to passes none. This replaces the per-frame `settled` task, so a frame with hooks costs one
     channel send to the worker, not two. Publish-`OK` re-emits pass none.
  3. `on_event_seen(&Arc<Event>)` runs only on `Some`: the event is valid and kept or already
     held (a repeat gets the held `Arc`; superseded and ephemeral events count). A frame whose
     event is invalid, deleted or expired fires nothing. The hook gets no way to tell those three
     apart. Order is unchanged: `on_change` first, then `on_event_seen`; `on_eose` and
     `on_closed` stay behind every event sent before them.
  4. `on_event_seen` was "every frame, valid or not" (A44, [Subscriptions](subscriptions.md) A45):
     an app that counted frames now counts verified events. The REPL's `events_seen` is the count
     of those.

- A51. **`Relay::connection()` replaces `connected()` (2026-11-03; built; the user's words are
  under "The relay pool on the status bar", Requested; replaces A19's `bool`).** The user asked
  for the pool on the status bar with a count per state, "something like [connected-indicator] x
  [connecting-indicator] y...." and whatever other states". An agent proposed four states, the
  user agreed ("yes, that's good"), and named the resting one `Disconnected` ("so it means
  "disconnected"?", yes). `Relay::connection()` is a `Live<Connection>`, `pub enum Connection {
  Disconnected, Connecting, Connected, Retrying }`, exported by `fava-relay` and by `fava`:
  - `Disconnected`: no session and no attempt in flight. It is the initial state and the state
    whenever the run loop waits with no demand.
  - `Connecting`: set right before `Transport::connect`, and again, after a session ends with
    demand left, for the short wait and the next attempt.
  - `Connected`: a session is open (A19's old `true`, from acquiring it until it ends).
  - `Retrying`: the last `Transport::connect` failed and the relay waits to try again (A4). It
    holds until the next attempt starts. `connect_error()` (A41) stays the reason.
  Only a real change republishes. `connected()` is deleted, with no shim; callers that asked "is
  the session open" compare with `Connection::Connected`. Observing it opens no connection.
  Agent decisions: the state after an open session ends is `Connecting` when demand remains and
  `Disconnected` when none does (it is not `Retrying`, since nothing failed to connect).
- A52. **A `Req` references several relay subscriptions (2026-11-03 agent decision; built).**
  A `Req` holds the set of relay subscriptions that cover its filters, plus the pending ones its
  uncovered rest went to. A subscription's refcount is the number of `Req`s that reference it
  (A9, `RelaySubscription::holders`); the relation is stored once, on the subscription. From the
  user's "refcount++ the a,b subscription" (2026-09-14 12:17).
- A53. **Plan order (2026-11-03 agent decision; built).** For each filter, a single subscription
  that covers all of it is referenced alone. Otherwise subscriptions are subtracted oldest first
  (by number, not by text), in one pass that stops as soon as one covers what is left. The rest
  joins a pending filter of a groupable subscription not yet written (A7), or opens a new pending
  subscription, one per filter as A7 says. A new `Req` with two uncovered filters therefore writes
  2 REQs where one REQ with 2 filters would do (the cap, A32). A pending subscription is widened,
  never narrowed, inside its window. `set_filters` runs the same plan against every subscription,
  the `Req`'s own included, references what it needs and only then lets go of the rest, so a
  subscription it keeps is not closed. A written subscription is never narrowed: a smaller filter
  that the subscriptions it holds still cover writes nothing, and a subscription is `CLOSE`d only
  when its last holder lets go (a fold, A57, moves the growing `Req`'s reference to its new
  subscription, A61). The cost
  is bandwidth until then:

  ```text
  follows {a..z}   -> REQ fava-1 authors:[a..z]          holds {fava-1}
  add c2           -> REQ fava-7 authors:[c2]            holds {fava-1, fava-7}
  remove m         -> nothing (fava-1 takes [a..z]-m, fava-7 covers [c2] whole)
  fava-7 EOSE      -> REQ fava-8 authors:[a..z, c2] limit:1   (A57)
  fava-8 EOSE      -> CLOSE fava-1, CLOSE fava-7         holds {fava-8}
  ```
- A54. **No routing change here (2026-11-03 agent decision).** `fava-routing` accumulates the
  filters it picks per relay and `fava-subscriptions` opens a fresh route on every change; the
  relay's covering makes both cost an in-memory replan and no wire bytes, as long as the route
  never loses a key it had: a route that does makes the relay `CLOSE` that key's REQ and open it
  again (fava A37, A45). The one cause found, `OutboxRouter` evicting the relay list of a key the
  replaced route still named, is fixed in the router (routing A14), not here or in
  `fava-routing`. A follow-up can stop
  re-routing on every change if replan cost shows up in measurement.
- A55. **Combined progress (2026-11-03 agent decision; built).** A `Req`'s `state` is
  `Closed(message)` if any subscription it references is closed on this connection, else `Pending`
  if any is not written, else `Active`; `eose` is true when all of them have their `EOSE`.
  `on_eose` runs when `eose` turns true (also at once for a `Req` that comes to hold only
  subscriptions that have it, A46); `on_closed` runs for each referenced subscription that closes.
- A56. **`on_event_seen` hears every verified frame on every referenced subscription (2026-11-03
  agent decision, following A44 and the user's rulings).** That includes events outside the
  `Req`'s own filters that a covering REQ carries, and an event that arrives on two referenced
  subscriptions is heard twice (A44's "repeats included"). A44 says `fava-relay` "hands each
  frame to the demands that hold the subscription"; the hook is the user's renamed `on_frame`:
  "call it on_event_seen() which provides the event id and the relay it was seen on"
  ([Subscriptions](subscriptions.md) A45). Matching events to demands is what he rejected
  ("fava-relay is fanning-out????!"), and he chose KISS for joiners ("no special treatment for
  late joiners"). A consumer that wants only its own matches checks them itself, as `fava-feed`'s
  pages do (it is `groupable(false)`, so nothing covers it).

  ```rust,ignore
  fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors([b, c]))
      .on_event_seen(|event, relay| { /* hears a's notes too while an open
                                         kinds:[1] authors:[a,b] REQ covers this one on `relay` */ })
      .start();
  ```
- A57. **A backfilled REQ folds into a new REQ for the whole filter (2026-11-04, the user's "ok,
  then we can just close sub2; create a new subscription with the full filter ([a,b,c,d]) with
  limit:0 -- when it eoses, then we close sub1?", quoted in Requested; the mechanism around it is
  the agent's).** A fold is tried when a relay subscription gets its `EOSE` (any, shared or not),
  and when a `Req` becomes the sole holder of a subscription (another `Req` let go of it or was
  dropped). It starts for a `Req` that is the only holder of two or more groupable, unclosed
  subscriptions that have their `EOSE` on the current connection (A61): a subscription two or
  more `Req`s reference is never a fold's input and stays as it is. It waits while a
  subscription only that `Req` references has no `EOSE` yet: that `EOSE` folds it in with the
  rest, so one change costs one fold. The fold's filter is the whole filter that `Req` asks for
  now, the user's "full filter", with the `Req`'s filters joined into one as grouping joins
  them (A7); it is never the union of the folded subscriptions' filters, so a value the `Req`
  no longer asks for is not carried over. A `Req` whose filters do not join into one does not
  fold. A fold starts only when it replaces at least two subscriptions with one, and not when
  the `Req`'s other subscriptions already cover all it asks for. If one of them already has
  that filter, it keeps it, and the `Req` lets go of the others. Otherwise
  a new relay subscription is opened under a new id with that filter, written at once
  (not after the debounce) with `limit: 1` (A58). It has no holders and covers nothing. Every
  joined subscription keeps its filter and its `Req`s, and is `CLOSE`d by nobody, until the new
  one's `EOSE`; then only that `Req`'s references to them move to the new one, and each old one
  is `CLOSE`d when no `Req` references it any more (one another `Req` references keeps serving
  it unchanged). If the `Req` changed during the fold so that the new one and its other
  subscriptions no longer serve all it asks for (a value it dropped and asks for again, which
  only an old one still carries), nothing moves: the new one is `CLOSE`d and the old ones fold
  again with what the `Req` asks for then. No `REQ` is ever written again under an id the relay holds, so the 2026-09-14 ruling
  "a sent REQ is never replaced" stands (A7). Until the `EOSE`, the joined subscriptions still
  cover new filters and none joins another fold. When a fold ends (its `EOSE`, its `CLOSED`, or
  all its joined subscriptions losing their holders), every subscription that waited behind it
  gets its attempt, except, after a `CLOSED`, the ones that were just refused, which the next
  `EOSE` that finds them tries again. The rule is about filters, not fields or follows: the
  user's example uses `#e` "to make sure that the functionality is not encoded in anything
  related to "follow"".

  ```text
  REQ fava-1 {kinds:[1], #e:[a,b,c]}                         EOSE
  add d:  REQ fava-2 {kinds:[1], #e:[d]}                     EOSE
          REQ fava-3 {kinds:[1], #e:[a,b,c,d], limit:1}      EOSE
          CLOSE fava-1, CLOSE fava-2
  ```

- A58. **`limit: 1` and opening the new REQ before closing the old one (2026-11-04 agent
  refinements of the user's choice, both confirmed by him the same day; relay behaviour read
  from source, not run).** The user wrote
  "close sub2; create a new subscription ... with limit:0 -- when it eoses, then we close sub1".
  Two things differ:
  1. The new REQ asks for `limit: 1`, not `limit: 0`. nostr-rs-relay 0.8.12 sends no `EOSE`
     for a REQ whose filters are all `limit: 0` (`subscription.rs:246`, `server.rs:1358`), so the
     old REQs would never close on it. strfry and khatru answer `limit: 0` with `EOSE` and no
     stored events; with `limit: 1` all three answer with `EOSE`, at the price of at most one
     stored event per fold, which `fava-events` already holds.
  2. The new REQ is opened before `fava-2` is closed, and both old REQs close on its `EOSE`.
     Closing `fava-2` first leaves the backfilled values without a REQ until the new one is
     installed, and the new one's `EOSE` is the first point at which every relay has installed
     it: khatru handles each message of a connection in its own goroutine (`handlers.go:166` in
     the newest release), so a `CLOSE` written after a `REQ` can run first, and it sends `EOSE`
     only after the listener is added. strfry sends `EOSE` before installing its listener but
     handles a later `CLOSE` through the same per-connection pipeline and replays from its last
     event.

  Cost, accepted by the user: each addition resends the full filter, so adding one follow to 1001
  pubkeys on three relays sends three REQs of about 67 KB each, 201 KB in all; each returns at most one stored event, so nothing already held is
  downloaded again. Avoiding the resend needs a second REQ for the additions. He accepted the
  resend ("ok, that's fine"; ledger, fava-relay and fava-relay-pools, the 2026-11-04 REQ-fold entry).

- A59. **Grouping uses the logical filter (2026-11-04, the user's "the fact that we executed on the
  relay adding a `limit` shouldn't be factored in when finding subscriptions we can group on").** A
  relay subscription keeps the filter it was asked for or folded to; the new REQ's `limit` is
  added only to that message. Covering (A8), joining (A7), folding (A57) and
  `Relay::subscriptions()` (A39) use the kept filter.

- A60. **Fold and the rest of the REQ model (2026-11-04 agent decisions).**
  1. Only subscriptions with their `EOSE` fold: closing one still backfilling would cut its
     backfill. Whichever `EOSE` comes last triggers it.
  2. Only subscriptions that exactly one `Req` references fold, and only for that `Req` (A61):
     lookups opened by separate `Req`s and released once answered would otherwise resend every
     value looked up so far on each fold, and a fold would copy other `Req`s' values into this
     `Req`'s new REQ. The REQs a `Req` shares are fixed from when it was placed; its own REQs
     (backfills, earlier folds) fold into one, and each later addition folds that REQ with its
     next backfill. A `Req` that only ever shares (every backfill covered by, or shared with,
     another `Req`) never folds. Two cases leave more REQs than a fold would: a REQ a backfill
     shares with another `Req` stays beside the `Req`'s own (the scenario in
     `a_req_batched_with_another_stays_on_their_req_when_the_other_grows` in
     `crates/fava-relay/tests/relay.rs`), and a fold opportunity that appears because the other
     holder let go waits until the REQs have their `EOSE`
     (`a_fold_waits_for_every_backfill`).
  3. A fold changes no `Req`'s progress and runs no `on_eose`. A late joiner's queued `on_eose`
     (A46) runs when every subscription the `Req` holds now has `eose` on the connection it joined
     on, so a fold in between does not cancel it. The `Req` keeps that connection until the first
     queued task takes it, so a `set_filters` before the task runs neither cancels it (a narrowing
     queues no task of its own) nor tells it twice (a move to other answered subscriptions
     queues a second task, which finds nothing to take).
  4. A `CLOSED` answer to the new REQ ends the fold: the joined subscriptions were never closed
     and keep their `Req`s and filters, and serve as before; the new REQ has no holders and is
     `CLOSE`d. The joined ones are not tried again at once, which the relay would refuse again;
     the next `EOSE` of a subscription their `Req` holds starts a fold that includes them; an
     `EOSE` for another `Req` does not, so a relay that refuses a large filter is not sent it
     again on every other `Req`'s `EOSE`.
     Cost, not guarded: on a relay that refuses large filters each later addition is refused too.
  5. A fold whose `Req` no longer references any of its joined subscriptions (it ended or moved
     away from them) has nothing to replace: its new REQ is `CLOSE`d, or never written. When it
     dropped only some, the fold continues and the rest move.
  6. A reconnect drops an unfinished fold's new REQ (it has no holders); every joined
     subscription is written again with its kept filter and no `limit` (A5) and folds again
     after its `EOSE`. The reconnect merge stays equal filters only (A48), so a refused union is
     never rewritten.
  7. Never written: a new REQ for a union equal to a joined subscription's filter (that one
     keeps it), and a `limit` on any `REQ` that is not a fold's new one.
  8. A written subscription is never narrowed (A53): a removed value stays in the joined
     subscriptions until a fold replaces them. The fold's new REQ carries only what the `Req`
     asks for at the time the fold starts (A61), checked again at its `EOSE` (A57). A `Req`
     whose filters do not join into one does not fold: routed `Req`s carry one filter per routing
     pass, each a subset of the next, which join (fava A37); a `Req` with two shapes (kind 1 by
     some authors and kind 7 tagging some events) keeps one REQ per backfill, which the cap
     problem still has.
  9. The new REQ carries the whole filter: for a 1000-key list about 67 KB per relay per added
     key, which is what fava A37 measured before covering. This is the cost of folding on every
     addition, which he confirmed over folding only near a relay's subscription cap
     (2026-11-04).

- A61. **Separate `Req`s never merge once their REQ is written (2026-11-04, the user's "subscription
  on relay1 with "#e":[1,2] should NOT merge with "#e":[3]", quoted in Requested).** His
  2026-09-14 "I don't want post-EOSE fucking merge" means this: subscriptions that were grouped
  into one REQ in the debounce window are not later merged with another `Req`'s demand. It does
  not forbid the fold (A57 to A60), which is consistent with it: a fold only combines REQs
  whose sole holder is the `Req` that grew, so it never copies another `Req`'s values into a new
  REQ and never moves another `Req`. A REQ two or more `Req`s reference is never a fold's input
  (an agent decision, 2026-11-04: the first version moved shared REQs' holders and wrote a REQ
  with values its `Req` never asked for). The new REQ is referenced by
  that `Req` alone; at its `EOSE` the `Req`'s references to the old REQs move and each old REQ,
  held by nobody else, is `CLOSE`d. The code keeps the one `Req` on the new subscription
  (`Request::fold_for`; `foldable`, `start_folds`, `complete_fold` in
  `crates/fava-relay/src/requests.rs`).

  Covering stays the ordinary rule (A8): a `Req` placed later is covered by whatever open REQs
  cover it, a fold's new REQ included once it has its `EOSE`, because covering writes nothing
  and widens no REQ. That makes the REQ shared, and a shared REQ is no longer a fold's input.
  A61 forbids widening a written REQ for another `Req`'s demand, not a `Req` referencing a REQ
  that already holds all it asks for.

  A fold writes the whole filter its `Req` asks for now, not the union of the REQs it folds, so
  values left in an old REQ by a `Req` that let go are not copied
  (`a_fold_writes_what_the_req_asks_for_now_not_the_union_of_its_reqs`). Values a shared REQ
  also carries are written again
  (`a_req_batched_with_another_stays_on_their_req_when_the_other_grows`): nothing the `Req`
  asks for then depends on another `Req` keeping a REQ open, and when the other `Req` lets go,
  the shared REQ simply closes instead of folding the whole list again. An event that matches both arrives on both REQs and is merged on
  arrival; the user accepted that duplicate traffic over subtracting what shared REQs cover:
  "yeah, that's fine; it's such a corner case that it doesn't make sense to try to work around it
  at the cost of extra machinery and performance..." (2026-11-04, ledger, the 2026-11-04 REQ-fold
  entry). It starts only when it replaces at least two REQs with one. It
  is tried on every `EOSE` and whenever a `Req` becomes the sole holder of its REQs
  (`a_req_that_becomes_the_sole_holder_folds_its_reqs`). A `CLOSED`
  answer to a fold's new REQ excludes its sources until the next `EOSE` of a REQ their `Req`
  holds (A60.4).

  ```text
  Req1 #e:[1]  Req2 #e:[2]   debounce   REQ a {#e:[1,2]}   (held by Req1, Req2)
  Req3 #e:[3]                           REQ b {#e:[3]}     (Req3 alone: a and b never merge)
  Req1 grows to #e:[1,4]:    REQ c {#e:[4]} EOSE           (a is shared: no fold; Req1 holds a, c)
  Req1 grows to #e:[1,4,5]:  REQ e {#e:[5]} EOSE; REQ f {#e:[1,4,5]} limit:1 EOSE
                             Req1 moves to f, c and e close; Req2 stays on a
  ```

  The full frame logs and holders tables of three timed scenarios with three relays are in
  `crates/fava-relay/scenarios/` (asserted by `crates/fava-relay/src/relay.rs`).

- A65. **`Relay::builder` replaces `Relay::new` and `Relay::with_req_debounce` (2026-12-02,
  [fava](fava.md) A56).** `Relay::builder(relay, transport, input) -> RelayBuilder` (`#[must_use]`)
  chains `.req_debounce(duration)` (default `DEFAULT_REQ_DEBOUNCE`) and `.auth_policies(policies)`
  (default empty chain, which declines) and finishes in `.build() -> Relay`. `Relay::new` and
  `Relay::with_req_debounce` are deleted so there is one construction door. `fava-relay-pools`'
  `FavaRelayPools::relay` calls
  `Relay::builder(url, transport, input).req_debounce(self.req_debounce).auth_policies(policies).build()`.

- A62. **The debounce length is a setup value (2026-11-04, the user's "provided at fava builder or
  something", quoted in Requested; constructor unified by A65).** A6's 5 ms is `fava_relay::DEFAULT_REQ_DEBOUNCE`, defined
  once. `Relay::builder(url, transport, input)` defaults to it, and `.req_debounce(duration)` sets
  another before `.build()`. `FavaRelayPools::builder(transport).req_debounce(duration)` holds the
  duration; the `build(input)` that `FavaBuilder::build` calls gives it to every relay the pool
  creates ([fava](fava.md) A56). It is one
  immutable value per relay: nothing changes it after the relay exists, and the first pending
  relay subscription still sets the deadline (A6). Any duration is accepted: zero writes at the
  next pass of the relay's task, and a large one holds every new REQ that long. There is no cap.
  Proof, on a paused clock: the first REQ is written exactly 5 ms, 0 and 60 s after the request
  (`a_req_waits_the_relays_debounce_before_it_is_written`).

- A64. **Connections, REQs on the wire and known relays are read from what the relays hold
  (2026-11-06, agent decision, for the user's totals, quoted in Requested; reconciled 2026-12-02).**
  The pool keeps every single-socket `Relay` in `FavaRelayPools::relays()` (`Live<Arc<[Relay]>>`),
  and each `Relay` owns its connection state, authentication state, and REQs.
  ```rust,ignore
  let relays = fava.pool().relays().snapshot();     // Arc<[Relay]> ordered by (url, creation_order)

  // Total pooled Relay handles (at least one per known URL).
  let pooled = relays.len();

  // Total connections: single-socket relays with an open session.
  let connections = relays
      .iter()
      .filter(|relay| *relay.connection().snapshot() == Connection::Connected)
      .count();

  // Subscriptions, as REQs on the wire, over all pooled relays (also available live via
  // `fava.pool().open_requests()`).
  let reqs: usize = relays.iter().map(|relay| relay.subscriptions().snapshot().len()).sum();
  ```
  - `snapshot()` is a plain read of the current value; reading `connection()`, `authentication()`,
    or `subscriptions()` opens no connection and creates no demand. `FavaRelayPools::open_requests()`
    provides the live sum of `Relay::subscriptions().len()` across all pooled relays (A39).
  - **Known relays** are the URLs `FavaRelayPools::relay` created at least one `Relay` for. At
    least one `Relay` per known URL stays retained after nothing uses it, while redundant
    disconnected idle extra sockets for a URL are pruned on lookup (A38). Relays named only in
    cached relay lists join when a read or write is routed to them (the user: "2", quoted in
    Requested).
  - **A connection** is a single-socket `Relay` whose `connection()` is `Connected`: a transport
    session is open. `Connecting` and `Retrying` are not connections. Because each `Relay` is
    strictly single-socket (A1, A20), counting `Connected` entries in `relays()` counts open
    sockets directly even when multiple accounts hold concurrent sockets to the same URL.
  - **A subscription on the wire** is one `RelaySubscription` in `Relay::subscriptions()`: one REQ
    kept on one relay. `Req`s with equal groupable filters share one, so this is fewer than the
    `Req`s (each entry's `holders` says how many share it). It includes REQs not yet written
    (`Pending`), ones the relay closed (`Closed`), and ones with no holder whose `CLOSE` is not
    written yet; an app that wants only written ones filters on `progress.state`. Subscriptions
    the app opened are a different count ([fava-observations](observations.md) A23); the app picks
    the one its context needs (the user: "both, depends on the context").

- A36. A relay that sends an event whose id or signature fails verification is to be counted.
  `fava-relay` does not verify: `fava-events` does ([fava-events](events.md) A52) and drops the
  failing event. Today `accept` returns nothing, so nothing is counted and `Relay::invalid_events`
  does not exist; how a failure reaches the relay (an `accept` result or another path) is a pending
  decision. Intended: the relay adds each failure to one
  per-`Relay` total, and `Relay::invalid_events()` is that total as a `Live<u64>`. The subscription
  observes it once for that `Relay` and reports it as `RelayReply::invalid_events`
  ([fava-subscriptions](subscriptions.md) A7). The total stays with that `Relay` identity across its
  REQs and reconnects; separate `Relay` instances, one per URL, have separate totals. The relay
  stays connected and no relay policy is added; what an invalid event costs is the app's call (the user's "flag this to
  the app in some way, perhaps disconnect", 2026-07-11 08:00, is met by the flag).

## Design

### Crates

`fava-relay` is one single-socket relay and `fava-transport-websocket` talks to the network (A1).
`fava-relay-pools` owns the per-URL pool of single-socket `fava_relay::Relay` handles and returns
one through `FavaRelayPools::relay(url, account)` (A38). `fava` assembles the pool with its
transport and event callback.

```rust,ignore
let pools = FavaRelayPools::builder(transport).build(input); // FavaBuilder::build does this
let relay = pools.relay("wss://relay.example".parse()?, Some(alice));
let req = relay.request(
    vec![FilterSnapshot::new().author(bob)],
    ReqOptions::default().with_account(alice),
);
let progress = req.progress();                          // Live<ReqProgress>
let sent = relay.send(signed_event, Some(alice)).await;
let document = relay.nip11();                           // Live<Option<Result<RelayDocument, String>>>
let connection = relay.connection();                    // Live<Connection>
let auth = relay.authentication();                      // Live<RelayAuthState>
let why_not = relay.connect_error();                    // Live<Option<TransportError>>
let reqs = relay.subscriptions();                       // Live<Arc<[RelaySubscription]>>
let held = pools.relays();                              // Live<Arc<[Relay]>>
let open = pools.open_requests();                       // Live<usize>
```

### `Relay` identity and pooling

`FavaRelayPools::relay(url, account)` pools single-socket `Relay` instances per canonical URL
(A1, A38). Unauthenticated work across any number of accounts shares one `Relay` and one socket per
URL. On lookup, `FavaRelayPools` prunes redundant `Connection::Disconnected` and `Relay::is_idle()`
extra `Relay`s for that URL (always retaining at least one `Relay` per known URL), then selects in
order: `ExactAccount`, then `Unattributed`, then a newly created unauthenticated `Relay` (A20,
A38). [fava-subscriptions](subscriptions.md) and [fava-publications](publications.md) pass their
resolved acting account to `FavaRelayPools::relay` (A16, A20). The pool holds no socket and places
no connection demand itself; `FavaRelayPools::relays()` exposes `Live<Arc<[Relay]>>` ordered by
`(url, creation_order)` and `FavaRelayPools::open_requests()` sums open REQs across all pooled
relays (A39).

### Connection

A `Relay` owns strictly one WebSocket connection while something holds it and never multiplexes
sockets (A1, A2). The first holder starts connecting at once, in the background (A3); the last one
leaving closes the connection, while the `Relay`, its `connection()` value and its document stay. A
dropped connection is retried while held, with a growing wait capped at 5 min (A4), and every new
connection gets back everything still held on it (A5). `Relay::check_connection()` (and pool-wide
`FavaRelayPools::check_connections()`) lets apps trigger an immediate liveness probe on `Connected`
relays or cancel backoff and reset failure counts on `Retrying`/post-drop waiting relays while
leaving in-flight dials and `Disconnected` relays untouched (A68). `connection()` says where the
socket is: `Disconnected`, `Connecting`, `Connected` or `Retrying` (A19, A51), `connect_error()`
why the last attempt to open it failed (A41), and `authentication()` its live `RelayAuthState`,
starting `Unauthenticated` and resetting to `Unauthenticated` on every disconnect (A19). When
multiple accounts require separate sockets on one URL, `FavaRelayPools` pools separate
single-socket `Relay` instances for that URL (A20).

### REQ

`relay.request(filters, options)` returns a `Req` at once; `options` (`ReqOptions`, A44) carry
the request's callbacks and whether it may share a `REQ`. The relay decides what goes on the wire:

- **Sharing.** A groupable request references the relay subscriptions that cover its filters,
  whole or in part, unless one is closed (A46, A52); a request that is not groupable has its own
  (A47).
- **Before sending.** New relay subscriptions wait for a few milliseconds from the first one
  (A6). While they wait, compatible filters become one (A7). A REQ made after they were written
  is not added to them.
- **After sending.** A new REQ is matched through the relay's ordered posting index against open
  and pending relay subscriptions; it references those that cover all or part of it, and only what
  is not covered is absorbed into a pending filter or sent (A8).
- **Never replaced.** A relay subscription, once written, keeps its id and filters until its
  last REQ drops and it is `CLOSE`d (A7, A9). It is written again, unchanged, on a new
  connection or after AUTH (A5, A20). A filter that grows ends as one REQ by a new subscription
  under a new id for the union, never by rewriting one (A57).

Internally, `Requests` (`requests.rs`), `FilterCandidates` (`candidates.rs`), and `PendingSends`
(`pending_sends.rs`) maintain reverse membership links, incremental per-demand progress counters,
dirty-demand fold reconciliation, per-owner ready queues with writer-boundary cancellation,
replacement handoffs for `CLOSE` admission, O(1) session liveness counts, a shared AUTH parked-entry
index (`parked.rs`), keyed reconnect merging, and changed-row snapshot detection so established
socket operations scale with the affected demands, candidates, holders, and ready frames rather than
unrelated subscriptions.

A REQ yields no events: what the relay sends goes to `FavaEvents::accept` with the relay as its
source, and everything that shows events reads them from [fava-events](events.md) (A12). The REQ
reports the relay's answer as `Req::state()`, a live `ReqState` (A11). Replies from a dropped
connection do not change it (A13). Subscription ids are the relay's own (A10).

### Sends

`relay.send(event, account)` gives the relay's `OK` answer with its message (parking without a timeout
on `auth-required:` while authentication runs); until then the event is written again after a
reconnect. `send.progress()` counts real connection attempts while that send is held; what a
publication does with that count or the answer is [fava-publications](publications.md)'.

### NIP-11 and notices

`relay.nip11()` is the relay's document, fetched over HTTP without connecting and fetched again
on each new connection (A17). `relay.notices()` streams `NOTICE` texts (A18).

### Authentication

NIP-42 authentication is built directly into each single-socket `Relay` (A19, A20, A21).
`RelayBuilder::auth_policies(...)` installs the ordered policy chain on the socket (and
`FavaRelayPoolsBuilder::auth_policies(...)` provides it immutably to every pooled `Relay` at pool
build time, A66). Callers pass
optional acting account via `Relay::send(event, account)` and `ReqOptions::with_account(account)`
(never a signer). On
`RelayMessage::Auth { challenge }` and `auth-required:` refusals (`CLOSED` / `OK false`), the socket
evaluates its policy chain, signs kind `22242` `ClientMessage::Auth(event)` via `fava-signer`,
publishes its live state through `Relay::authentication() -> Live<RelayAuthState>`, reports account
compatibility through `Relay::account_match()` for `FavaRelayPools` selection, and rewrites all open
`REQ`s and waiting sends once `OK true` arrives. The policy chain, acting account selection, and
refusal handling are [Authentication](authentication.md)'s.

### Wire and transport

`fava-relay` re-exports `ClientMessage`, `RelayMessage` (with `RelayMessage::Ok.message: String`),
and `WireError` from `fava-primitives::wire` and delegates `encode` and `decode` to it (A69,
[fava-primitives](primitives.md) A25), while owning the client `Transport` contract (A23). Each relay
message is decoded once and handed to what it answers (A21). Callers use the relay's verbs; nothing
outside `fava-relay` builds a `ClientMessage` on the client side. `WebSocketTransport`
is the production transport. It bounds dialing at `20 s`, monitors every open socket by default
with `30 s` idle WebSocket `Ping` and `10 s` `Pong`/inbound-activity timeout (excluding control
frames from `on_traffic` and stopping the session before non-blocking terminal `incoming` delivery,
A63, A67), skips unreadable text and unhandled message types within the same session, delivers
decoded `NOTICE` messages, supports immediate probes via `check_liveness()` (A68), and reports
actual socket termination as a transport error (A18, A21, A23). The relay owns reconnection and
protocol execution.

### Not part of relays

Search, negentropy, relay scoring, recent-check memory and address filtering (A26, A27).
