# fava-publications

How an app publishes an event: admission of one exact event, signing that may wait, destinations
from explicit relays or routers, each relay's answer, stopping, and restart. `fava-publications`
owns this and hands its state to an app-provided publication store. Encoding, files and retention
belong to that adapter. Which account, relays and routing one operation
uses is in [fava-scope](scope.md); signers and signing are in [fava-signer](signer.md); how a retained
publication shows in reads is in [fava-subscriptions](subscriptions.md); how routers choose relays is in
[fava-routing](routing.md); how a relay sends, resends and answers `OK` is in [fava-relay and fava-relay-pools](relays.md), and
its AUTH in [Authentication](authentication.md). How protocol crates build their events is in
[Protocols](protocols.md).

## Requested

Messages marked *predecessor* were typed in sessions of the earlier repositories (nmp, fava) that
fava2 replaced. They are quoted where they state a publishing direction that still holds, or one a
later message changed. Names in them (`nmp`, `WriteIntent`, receipts, `EngineCore`) are the
predecessors' own. Three topics with changes of direction follow the main list in their own
subsections: [signing before publishing](#signing-before-publishing),
[storage and retention](#storage-and-retention), and
[editing replaceable events](#editing-replaceable-events).

> another thing the agent should know, offline-first and optimistic publishing; I know ../nampplets made a mistake wrt to optimistic publishing recently; check its logs and add responsibility of guiding apps towards these things

2026-07-25 00:37, Claude Code session `5a26b3fa-037a-450e-baf4-cac419bbe8dc`. *Predecessor.*

> the reason why I think reading from the outbox via a separate thing creates a second path of what should already be being served through one path; livequery must already serve stuff from the pending items, otherwise if I publish something we need to fake the optimistic publishing synthethically, but if the "pending publications" behaves exactly like a relay it's just another entity (like a relay) that sends us an event.
>
> I might be persuaded that my thinking here is not correct, so feel free to push back, it's more of an instinct that I have

2026-07-26 23:35, Claude Code session `d736eb69-e133-4baa-a046-666d7e0bb2ec`. *Predecessor.* The
first statement that pending publications are read through the one ordinary read path; restated
for fava2 on 2026-09-07, 2026-09-15 and 2026-09-19 (below).

> literally all events, nip29 or not, have the same problem; obviously nmp should allows for the creation and signing without having to specify pubkey, created_at; there should be something that allows apps to say "here is the event, roughly, that I want" and nmp would fill in whatever is missing (i.e. no created at? add it. no pubkey? add it. no id? add it) the app should just say "use the active signer" or "use this explicit signer" (for when it wants to publish with a signer that is not the currently logged in one)
>
> this is not particular to nip29 in anyway and should be resolved by nmp but not in a way that nip29 is concerned about; it's the same for everything

2026-07-28 15:47, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*

> … I dont think unsigned should exist nor draft; I think "event builder" is a better name for what this is?
>
> it should demand the kind
> …
> about identity: it should default to using the identity active with an optional signer; whether it's on the call to creating the event builder or a .with().. I don't have a strong preference one way or the other; whatever is more ergonomic.

2026-07-28 16:08, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* The
publish input is an event builder; the author defaults to the current account.

> 1. obviously nmp needs to allow apps to set the created_at..., arbitrary tags, it should be able to provide ANYTHING.
> …
> 3. bare. It is not only overengineering; it's wrong for many other reasons; it's not just nip29 that should say "publish event x to relay y", an app might offer a "publish this event to relay: [_user_input_here_]" -- there are many many reasons to publish to a specific relay instead of outbox. …

2026-07-28 20:16, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor*,
answering an agent's questions on which fields an app may set and how a destination relay is
given.

> … the app should be able to say "publish this event" and it would default to using outbox.
> …
> Or the app might say "publish this event to this exact relay I'm giving you". It just might be, for example, that the user sees a cool event from someone they follow and they right click in their app and decide to publish that exact signed event, as-is (i.e. signed by the user they follow) to their own personal archive relay.

2026-07-28 20:23, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* An
already signed event, by any author, can be published as it is. *Adjacent* (routing): the default
destinations come from routers.

> … at publish time, including after a crash, when the app is restarted or whatever and we decide that we want to publish the stuff or when the app comes back online and the unpublished event queue starts getting drained calculations according to whatever routing has been decided is performed
> …
> I don't know if these "nip17" or "nip29" or "drafts" label are even needed or not, ideally that's not something the app has to concern itself with and it's either "figure it out how to route whatever I'm publishing" or "use these exact relays"; but the idea is that at publish time things just work

2026-07-28 20:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*
Routed or explicit, and routing keeps working across a restart.

> about 3. remember these events, by the time they are attempted to be sent are already signed, so they are idempotent at the relay level; publishing to relay1 event with id 1 twice is completely harmless.
> …
> Perhaps that's what routing actually is, just a way to turn an item that has Auto in the queue to something that has Explicit on the queue.
> …
> I don't know, these are just ideas, not sure what's the right approach …

2026-07-28 20:56, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* The
"Auto into Explicit" view of routing is an idea.

> an outbox can end too; for example, if the user is p-tagging 3 users and only one of them has a 10002 and we know the other two don't have one, once we have the relays we'll publish to for the author's own relay + any app relay + some of the 1-p-tagged-user that did have a 10002 then the outbox item is consumed.

2026-07-28 21:00, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* A
routed publication's routing can finish; restated for fava2 on 2026-09-07 10:32 (below). On master
a routed publication closes its destination set when its routers finish (A13).

> update your notes; because yes, this stuff is needed too
>
> and "do we have a 10002 for these three users" is very knowable: the moment we receive EOSE from the indexer relays we use we know, one way or another, whether we have a 10002 or not.

2026-07-28 21:03, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* When
routing has finished is knowable (A13).

> … 3. yeah, once we know "this event goes in relay 1, 2 and 3" it's been routed; it might have not been published and it sits on the publishing queue, but it's been routed. Whether you consider that "done" it depends on your position; it's done in terms of routing.
>
> 4. Yeah, a DM that's been published while we were offline and we didn't know a dm relay list for that user doesn't exist it's a failure; there's no way to know that at acceptance time in the same way that we can't know if the user says "when you go online publish this to wss://non-existent.com"
> …
> This way of popping up a "we were trying to publish to relay X and it didn't work" or "we were trying to route this event but it didn't work" needs ato exist because there are many ways we'll find ourselves there …

2026-07-28 21:19, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor*,
answering an agent's questions on NIP-17 routing. Being routed and being published are different
facts; failing to reach a relay is shown to the app, not decided at acceptance.

> … Sure, that write-plane design, I don't know what you mean, but yes, of course it should be persisted. …

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*
Publishing work is persisted.

> 1. yes, but the app needs to be able to know about this; this is not unique to nip29 in anyway nor should require any nip29 machinery; this is something that must be present throughout any publishing flow. I.e. if I try to publish a kind:1 which routing says that should have published to relay 1, 2, 3 and 4, the app needs to know which relays accepted it, which relays rejected it and why (i.e. relay unreachable (temporary, might be retried), "this user is not allowed to write to this relay" (permanent)) …

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor*,
answering an agent's list of implications of multi-relay groups.

> btw, tagging events should be a primitive that the eventbuilder provides, so that Nmp can provide proper tagging, like "a" tagging, "e" tagging, tagging the "p" author of the previous event, leaving relay hints; all that stuff shouldn't be up to each app to figure out …

2026-07-29 13:27, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*
Restated for fava2 on 2026-09-04 (below).

> yes, that's good; treat it as permanent.
>
> no, obviously I don't want things that are rejected permanently to be retried forever; and even things that are seemingly temporary like a relay offline or a rate-limit shouldn't be attempted forver!

2026-07-29 13:37, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.* An
agent proposed treating a relay's rejection as permanent; the user agreed and added that nothing is
attempted forever. A refusal is final, and an unreachable destination is given up under A12.

> "Route resolution parks and never abandons." => it's important that apps have very simple way of checking this kind of thing; anything in the durable publishable queue and acutally published events  should be able to be known

2026-07-29 13:41, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*

> … this is also grossly insufficient; is there no module associated with sending the event to the app relay? who says "lane queued"? where is this queue, like in what part of NMP? what state can the app see throughout this process if it wants to inspect what's happening with the event (i.e. if it wants to say "it was published to relay 1, 2 thus far"). …

2026-08-11 11:13, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. *Predecessor*, about an
agent's visualization of the publishing flow.

> … this is incorrect; we already put sig: "0000000..." while the remote signer responds; I'm very confident this is something you told me you had already done somewhere else (although I wish the sig wasn't a bunhc of 0000 but rather either null or "" or something like that or even explicitly "signature-pending")

2026-08-12 10:17, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. *Predecessor*, answering
an agent's claim that an event waiting for an unavailable signer cannot be shown. The waiting event
is shown; the user would rather its signature were empty than all zeros. Master's retained
signature is absent (A4).

> … 10. group.publish, also taking engine, and authorPubkeyKey is stupid, same concept: should just use the active signer by default or accepts a signer when it will be signed with something else.
> 11. kind of an addendum, but perhaps it would be better if EventBuilder allowed receiving a signer, and by consequence anything build on top of it like chat() or hwatever -- instead of group.publish(). What I'm thinking is, that we currently (I think) if we are offline and we attempt to publish an event and we are using a nip46 signer, we need to distribute the unsigned event (we don't have a signature from the remote signer until we go online, but if I say "hello" in a chat, while offline, it should show up on anything that has an nmp.observe() that matches it. But, obviously, it must carry the right pubkey, even though I don't have a signature yet. …

2026-08-12 11:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Predecessor.*

> … 10. ok. The NIP46 support is WIP, but we want to architect considering that signatures are async and can take actual real time.

2026-08-12 11:37, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Predecessor*, accepting an
agent's answer to item 10 above.

> … and I'm kinda confused, not saying is wrong, but I want to ensure we are not making this more complex than it needs to be and that we don't violate YAGNI too much, agian, not saying we are violating it, but let's ensure that the types, states and all that earn their keep.
> …
> yes, if a relay says OK true means that they accepted the event (i.e. they didn't have a newer version of that same coordinate)

2026-08-12 19:33, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. *Predecessor*, about an
agent's split of a relay's acknowledgement from a later read-back.

> ok, that makes sense; the GaveUp will have to include an offline relay forever, but once that's fixed the deletion of old write intents that are properly terminated will be automatically fixed in that case too.

2026-08-15 09:29, Codex session `01a004ac-cef7-7510-9b86-60f16261e891`. *Predecessor*, agreeing
with an agent's pushback that deleting finished writes only works once a relay that stays offline
eventually counts as given up. At 09:35 the user made that give-up "a follow up, not something we'll do in
this effort", which schedules it and does not withdraw it. Not on master (A12, A19;
[Requested, not met by master](#requested-not-met-by-master)).

> we need to have a way to kick out writes that are waiting for a relay to show up; i.e. if a write intent wants to publish to r1,r2,r3 and r3 has been unreachable for a month, we can't let that write intent feel "incomplete" -- there should be a point where that write intent says "yeah, kinda done, we couldn't publish to r3"
> …
> this is fresh design, we're $whiteboard ing

2026-08-15 11:24, Codex session `01a004c2-081b-7292-832b-14358e906033`. *Predecessor.* An idea;
the rest of the message sketches swapping an unreachable recipient relay for another of that
recipient's relays. Not built (A12, A13).

> the app shouldn't provide any stupid made up ID OBVIOUSLY
> there should be no stupid pagination either

2026-08-17 11:06, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*, about
an agent's list of receipt-lookup calls taking app-made tokens and paging. The publication's
identity comes from fava (A1).

> … this is such a completely YAGNI totally hallucinated fucking requirement!

2026-08-17 11:39, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*,
answering an agent's explanation that a republished message with a fresh timestamp was being
treated as the same write. A republish is a new publication (A25).

> show me real code examples:
>
> 1. an app publishes, doesn't care about status, just that nmp says "yeah, ok, I'll handle it"
> 2. same but the app wants to say "published!" (whatever that means)
> 3. same but the app wants to show "published to x relays" where x is updating as relays respond OK=true

2026-08-17 15:00, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.* The
three uses an app has for a publication.

> what the fuck are you checking??!?!?!?!?!? WHAT?! FUCKING ASK ME WHAT ARE THE FUCKIGN REQUIREMENTS AND I ALREADY FUCKING TOLD YOU THAT I WANT THE SIMPLEST DESIGN THAT ACCOMPLISHES AN APP NOT HAVING TO CARE PAST "NMP ACCEPTED THE FUCKING PUBLISHING" AND AN APP BEING ABLE TO SHOW THE RELAYS THE EVENT SHOULD BE PUBLISHED TO PER WHARTEVER FUCKING ROUTING WAS DECIDED, AND WHETHER/WHEN IT PUBLISHED TO THOSE FUCKING RELAYS --- STOP TALING ABOUT "WHAT'S ARELADY THERE" WHAT'S THE EASIEST FOR YOUR FUCKING LAZY ASS, WHAT SOME FUCKING OTHER FUCKING AGENT SAID I NEED YOU TO ACTUALLY WORK

2026-08-17 15:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*

> the app also needs to fucking know if the event is failing to be signed (i.e. a remote signer is not reachable) so that's also something we need to know -- this is what you should be doing, help me go through the corner cases to idnetify what's not captured from my requirements you piece of shit

2026-08-17 15:38, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.* On
master a signer that cannot answer leaves the sign request pending in the signer, which shows its
own reachability ([fava-signer](signer.md) A2); a restored publication whose author's signer was
not provided shows `SignerUnavailable` (A40).

> 1. apps need to be able to show exactly what the relay responded both with ok=true and ok=false
> 2. no need for ack time on when the relay answered …

2026-08-17 15:52, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*
Changes the "when" of the 15:35 message: no answer time is kept.

> 1. Sent is kinda worthless to be honest, so let's do whatever is the simplest about it
> …
> 5. I don't know, what's engine.write() for? is it to get a status on the write intent thing? if that's the case and the thing was evicted it would be "no found" or something right?

2026-08-17 16:38, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*,
numbered answers to an agent's questions on publishing that the archive does not keep. No "sent"
state is kept (A9); a finished publication may be gone when looked up (A19;
[Requested, not met by master](#requested-not-met-by-master)).

> via a subagent: add this to the canary: when it publishes it should be able to show: event id, relays where the routing has decided to send and the relays where it has published to with their status / ok message verbatim

2026-08-17 16:44, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*
*Adjacent* ([E2E apps](e2e-apps.md)): `fava-repl`'s `publication_progress` showcase shows these.

> 1. yeah, I don't need so much visibility into backing off, I don't care, whatever is easiest …

2026-08-17 17:11, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*, first
of two numbered answers to agent questions the archive does not keep. Apps see no backoff (A9, A12).

> let me be clear; I will push very hard against a "just fucking keep it in nmp-engine" -- if that's the call there better be a good defense on how it will have a very bounded way of not getting state and responsiobilities intermigneld all over

2026-08-17 17:12, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*
Publishing is its own owner, not part of an engine.

> … the app says groups = nip29::group.on(['relay1', 'relay2'] (or whatever the actual code is)
> groups.publish(\<some-event-goes-here>)
>
> groups.publish is nip29 code, underlying the crate will add whatever h tag, and say "nmp, publish this event to relay1 and relay2" …

2026-08-17 20:02, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. *Predecessor*,
answering whether a group's destination is automatic or explicit. *Adjacent* (protocols): a
protocol crate names the relays its events go to; how it does so on master is in
[fava-scope](scope.md) (A15 there).

> yeah, WriteIntent should be able to take the relay list to publish to like nmp.publish(eventBuilderOutput, ['relay1', 'relay2']) -- right?

2026-08-17 21:11, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*

> publish(event, relays?, signer?) ?

2026-08-17 21:16, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*
Relays and signer given with the publish call; changed for fava2 to one scoped call
(2026-09-10 and 2026-09-17, below, and [fava-scope](scope.md)).

> … apps DO need to say "sign with this fucking signer"!!!! jesus christ!
>
> capabilities (if by that you mean nip29, nip02) shouldn't be determining the author themselves, that's not DRY, nor SRP, it should be the underlying mechanism (event builder I guess?) that does that; not redoing the same fucking code in a million places. like on swift it could be nmp.follow(bob, as: alice) or nmp.follow(bob) (follow with the current account) …

2026-08-17 21:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*

> by default: publish per outbox
> app relays ALWAYS FUCKING READ AND FUCKING WRITE IN THEM
> indexers: always publish kind:0, kind:3, kind:1xxxx events in them

2026-08-17 21:28, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*
*Adjacent* (routing): which relays a routed publication reaches is the routers' job
([fava-routing](routing.md)).

> "Reacting inside a NIP-29 group breaks." => THAT'S TRUE -> WE NEED THESE EVENTS TO ALSO PROVIDE A NON-BATTERIES-INCLUDED-WE-WILL-PUBLISH-FOR-YOU. The publish function should be just a nice wrapper on the primitive that only constructs the event and returns it.

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*
Constructing an event and publishing it are separate; protocol helpers return builders.

> app relays get read/published to when no explicit relay is provided

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*
*Adjacent* (routing).

> that's completely the wrong injection point -- nip42 should be (and I'm pretty sure already is) something the app gets called by when a relay says "I need you to auth" -- not something that a write intent says

2026-08-17 21:45, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*
*Adjacent* (authentication): a publication does not carry AUTH choices.

> WritePayload "build me an event" ? isn't that event builder?
> "run this replaceable operation" isn't that WriteIntent?
> "publish this already-signed event." => isn't that nmp.publish(\<some-event-json>)

2026-08-17 21:47, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.* A
publish takes a builder or an already signed event, with no third input kind.

> although when we're publishing we already know the pubkey we're publishing as so asking the code to also send us the pubkey through some other means it's kind of dumb

2026-08-17 21:49, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. *Predecessor.*
*Adjacent* (authentication): the publishing author is known from the event.

> … nmp-publish should become its own crate.
>
> author_route_needs or anything like it should not be part of it -- that's routing concern, publish is not concerned with how to route. …

2026-08-18 19:02, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*,
answering an agent's crate-split question.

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

2026-08-18 20:47, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.* The
offline scenario the design must satisfy; restated for fava2 on 2026-09-03 (below).

> created_at stamped on monday *is* right …

2026-08-18 20:52, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*,
answering whether an event written offline on Monday and sent on Tuesday keeps Monday's
`created_at`. It does (A3).

> A relay that keeps failing eventually gets given up on: yes, give up after a while
> Don't hammer relays the instant the app reopens: yes, obviously …

2026-08-18 21:01, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*,
answering an agent's design points; both lines quote the agent's point, then the user's answer. Not on
master (A12; [Requested, not met by master](#requested-not-met-by-master)).

> "a signer has it" is meaningless, we sent it for signature and we're going to receive a signature back, or not -- there is no "the signer has it and it will answer next week", the signer is usually stateless …

2026-08-18 21:04, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.* A
signing request is not state to keep; restated for fava2 on 2026-09-04 (below).

> "app can ask what happened to a post after it finished." => yes, cheap version, once it achieves finality it collapses into whatever was the result (published to x, y and z, couldn't publish to r1, error: "we dont want your events in this relay" …

2026-08-18 21:27, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*,
quoting an agent's point that an app can ask what happened to a post after it finished; the user
agreed, in its cheap form.

> an app can retry a specific relay later just by sending a new publish of the raw (signed) payload, exactly like they are able to publish someone else's event to a relay they want -- no need to "retry" the same write intent. …

2026-08-18 21:40, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*
There is no retry call on a publication (A25).

> … REQ-ID-009: if the relay asks for auth to publish, the app's logic of how to handle should be ran; if the app decides we dont auth then that publishing responsibility is terminated with the auth failure. …

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor*, ruling on a
candidate requirement an agent listed. *Adjacent* (authentication).

> … let's ensure that, just because today's it's not implemented in this way (SPECIALLY because its not implemented this way!) that the spec does gather that we want signing to go through one door instead of being something that each part has to figure out. …

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor.* The same
message's delta-publishing part is under
[editing replaceable events](#editing-replaceable-events).

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, but primitives should be carefully designed instead of, for example, having many different ways of construting an event.
> …
> .content("hello {}", bob) // this makes the bob user get replaced with hello nostr:nprofile1.... and bob's pubkey to get properly p-tagged
> .tag(event) // this makes nmp tag the event properly, including automatically adding relay hints, pubkey hints, etc.
> …
> but this react function wouldn't roll it's own functionality, all it would be doing is packaging the right primitives
> …
> again - this is all just pseudocode, I'm just making a few points

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor.* One way to
publish; the code is pseudocode. Tagging from a target event and from a public key and replying
are `fava-event-builder` methods (A8: `tag_event`, `tag_pubkey`, `reply`), and writing mentions
into content is its `content!` macro (A15).

> … 2. let write = fava.by(my_public_key).publish(edit)?; => the `.by(my_public_key)` is OBVIOUSLY completely unnecessary, right???? …

2026-08-25 15:48, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. *Predecessor.* Publishing as
the current account needs no author argument.

> can't simple-groups like "extend" the EventBuilder thingy?
> …
> obviously this doesn't mean that eventbuilder crate knows about simple groups -- the simple groups crate would like "add" functionality to event builder crate -- I don't know if there is such a concept in rust.
>
>
> these are just ideas

2026-08-26 12:20, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`. *Predecessor.* An idea.

> no, after simple_groups it must remain an event builder -- why does it need to turn into a wrapper? what other alternatives can you think of?

2026-08-26 12:26, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`. *Predecessor.*

- An agent explained that relays chosen on a builder are local delivery data, not part of the
  signed event, so adding a relay leaves the event id unchanged; the user answered "ok, yes, that's
  what I want" (2026-08-26 12:39, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`,
  *predecessor*). On master the relays travel in the scope, never in the event input (A16).

> 1. Event builder should have a way of taking a raw unsigned payload. That’s for sure but independent of this.
> 2. Simple groups should return the event builder. Yes. That should likely be the norm. Mutation is normally desirable until the very last moment where we need to sign the event
> 3. Nip29 should be appending the relays it wants to publish to and have those in the event builder. The .to(relays) at publish time must not be necessary.

2026-08-28 04:23, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. *Predecessor*, typed in
Telegram, answering an agent's description of what the simple-groups constructor returns. Point 3
is not withdrawn: the user's later words make one scoped call carry the account and relays
(2026-09-10 08:57, 2026-09-17 07:59, below) but do not say whether a protocol crate's relays must
still be named when publishing. On master the group crate returns a `Scope` the app publishes
with; the question stays open in [Protocols](protocols.md) (A13 there).

> … this violates the "don't over-validate things" -- if the developer calls it like that just send it to the relay like that --- minimum validation

2026-08-28 12:57, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. *Predecessor*, rejecting an
agent's check that refused empty or oversized group edits before publishing. *Adjacent*
([Product](product.md)).

> so invite could perfectly not include it and it would be picked up like any normal event builder when it publishes, right? I'm pretty sure it doesn't belong there

2026-08-29 18:30, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. *Predecessor*, about
an `author` parameter on a group-invite builder.

> of course eventbuilder shouldn't pin any fucking author on new() -- it should work exactly like on ReplaceableEventEdit -- there's literally zero reason for it to behave differently -- is there?

2026-08-29 18:33, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, typed as the argument
of a `/opsx:propose` command. *Predecessor.*

- An agent asked how a builder without an author gets finalized; the user picked "Only publish
  finalizes it (Recommended)", the agent's option that publishing is the one place the author is
  set (2026-08-29 18:37, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`,
  *predecessor*).

> None of they should pin the author; at least I don’t think either should do that. Is there a reason they are pinning the author explicitly?

2026-08-29 23:54, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. *Predecessor*, about
the follow-list and bookmark builders.

> … It should just be account and stuff immediately related to it like publishing publishes with the right account, queries get automatically recompiled when the account switches if it’s using a $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. *Predecessor*, typed in
Telegram. *Adjacent* ([E2E apps](e2e-apps.md)): the account app shows that publishing uses the
right account.

> yes => .with_account()
>
> the publish as x on a connection owned by y could just be let evt = EventBuilder::new().by(x); fava.with_account(x).publish(evt) -- right?

2026-08-30 16:11, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor*,
answering an agent's offer to fold `.with_account()` in place of `.by()` and `.authenticated_as()`.
Changed for fava2 by `scoped` being the only way (2026-09-17, below).

> No, an app needs to be able to show the user a dialog and let the user answer and once the user answers something happens.
>
> For example if a user tries to send a message and it needs to be published and when we connect we see the relay says the user needs to auth before they can publish no auth should happen until the user ajswers and the moment the user answers it auths and publishes. (Obviously all as effects/signals, not by imperatively coupling everything together) …

2026-08-30 18:34, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor.*
*Adjacent* ([Authentication](authentication.md)): a send waiting on AUTH continues when the app's
policy answers.

> … About author, yes, with_account and yeah, the removing author being required from event builder is wanted.
>
> If I remember correctly we had an idea of allowing an app to say “publish this as bob, send it through Alice’s authed relay connection” though that kind of stuff is very very narrow and can be delayed if it’s hard to do

2026-08-31 21:26, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor.* The
second paragraph is an idea the user allowed to be delayed.

> The retry must NOT complete until there is a finality on the decision; so the publish on that relay shouldn’t advance unti there’s either a reject or an accept. There’s no giving up because there’s no retry because there’s no decision. …

2026-09-01 13:24, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor*, about a
send waiting for the app's AUTH decision. *Adjacent* ([Authentication](authentication.md)).

> Authentication denied is not a valid state of relay delivery outcome (which could just be called PublishingResult); authenticationdenied is about authentication status, not publishing
>
> What is CancelledBeforeHandoff?
>
> Why Ackonledgwd instead of just “success”?
>
> Retryable also sounds stupid; did it achieve finality on the relay or not? Retryable is not a state, it’s the lack of finality. Am I misunderstanding what you’re saying here? That number of enums for this sounds insane to me

2026-09-01 13:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor.*

> Unknown shouldn’t be a state.
>
> Other than that ok let’s go with that

2026-09-01 13:55, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor.* An
agent proposed per-relay states Pending, Attempting, Accepted, Rejected, Failed, Unknown and
Cancelled; the user agreed except for Unknown. Changed for fava2 on 2026-09-10 (below): a relay
either answered or not.

> 1. auth-required = Rejected when the app policy says not to auth to the relay
> …
> 3. there's no cancel after it's been sent to the relay, obviously
> 4. there should be no schemas.... just flatten it all to 1, this is stupid, there is no need to do schemas until things start getting built on this shit! …

2026-09-01 14:24, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor*,
answering an agent's open decisions. Item 4 also bears on storage (A18).

> 2. OH my fucking god!!! this should be SIGNALS! the connection moved from a state where the authentication was requested to a point where the authentication is either rejected by the policy or accepted by the policy, when it's accepted by the policy changes into authenticating and it either fails or succeeds, if it succeeds the connection is now authenticated as alice; the publishing resumes because the connection moved on to the state it wanted; if the connection had moved to state authentication rejected (by the policy) or authentication failed (by the relay) then the publishing goes into failed because authentication was requested to publish and the authentication didn't happen
>
> basically the publisher receives ok, failed, auth-required and goes into "I need to see a change in this connection's authentication state" and carries on from there.
>
> this is not so hard; it's a state machine with signals. …

2026-09-01 14:30, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor*,
answering what wakes a send parked on AUTH. *Adjacent* ([Authentication](authentication.md)).

> that's just rejected with a different reason

2026-09-01 14:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor*, about
a relay's `restricted:` refusal after AUTH.

> didnt I say not to name the shit RelayDeliveryOutcome? why is it not just PublishingStatus or something like that? is that not what it is?

2026-09-01 14:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor.*

> … If there were fucking REQs or fucking EVENTs waiting for a relay to go into state authenticated(bob) then fava-auth doesn't give two fucks, it doesn't know about that, the relay connection changing state is what fucking makes those things that were waiting to carry on. …

2026-09-01 15:05, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor.*
*Adjacent* ([Authentication](authentication.md)).

> … like a publish() might say, "I been told I need to publish to relay1.com, so I need to know when when relay1.com is in CONNECTED state", it just happen that it's already in connected state, but all publish() needs to know is "when relay1.com is in CONNECTED state transition state machine to send connection.event(\<payload>)" and the publish state machine has a thing that flips when it receives auth-required so that it goes back to "I been told I need to publish to relay1.com, so I need to know when when relay1.com is in CONNECTED state and in Authenticated(Bob)" and when/if relay1.com is in connected + authenticated(Bob) -> sends connection.event(\<payload>) again, if it goes into connected + authenticated_{failed,rejected} -> goes into terminal state "failed to publish because of xxx"

2026-09-01 22:07, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor*,
agreeing that the AUTH owner exposes no state for publishing to consult. On master the relay's
send carries this wait and ends in its `OK` answer ([fava-relay and fava-relay-pools](relays.md)).

> This shit is unnecessarily complicated. Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account.
>
> Logged in as Alice
>
> fava.publish(builder) signs builder’s event and publishes using relay1:authenticated(Alice) if one of exists, or relay1:unauth
>
> fava.with_account(bob).publish(builder) signs/publishes with bob’s account on relay1:auth(bob) or relay1:unauth
>
> Let evt = fava.with_account(bob).sign(builder)
> Fava.publish(evt) signs builder’s event with bob and publishes on relay1:auth(Alice) or relay1:unauth …

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. *Predecessor.* One way
to name the account; no account means the current one. `with_account` was later replaced by
`scoped` ([fava-scope](scope.md)).

> I truly don't understand what the complication is. If I say publish an event using Bob's account, how is it so fucking difficult? The moment it gets to publish, whatever fucking crate says, here are the relays. Here is the relay pool. Oh, I see that you wanna publish as Bob in relay one dot com. Okay. I'm gonna fucking give you the relay one dot com that is authenticated as fucking Bob. Oh, I don't have one. Oh, but I have a relay one dot com that is un authenticated. Okay. I will fucking use that. Oh, the recent one. Okay. The recent connection to really one dot com. Okay. I'm gonna start a demand for connecting with the really one dot com. And the moment the fucking thing changes state from disconnected to connecting, and it reaches connected, then publication can carry on. …

2026-09-03 06:23, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. *Predecessor*,
dictated. *Adjacent* ([fava-relay and fava-relay-pools](relays.md), [Authentication](authentication.md)): which connection
carries a send is the relay's. A minute later (06:24) the user said this was a rough high-level
description to be checked against the code base, not followed literally.

> add a part about signers
>
> there can be different types of signers, each in their own crate, signers can take time to answer or they might be temporarily unavailable

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor.*
*Adjacent* ([fava-signer](signer.md)): publishing waits for a slow or unavailable signer (A6).

> mention in spec the idea of higher level order builders like
>
> let article = fava_article::new()
> article.title = 'my article'
> article.content = 'nice one'
>
> fava.publish(article)

2026-09-03 08:21, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor.* An
idea; no such builder exists on master.

> add that apps hsould be able to bring in any event payload into the fold like let evt = EventBuilder.new({ tags: [ "boobs" ], content: "sdsdsd", created_at: 4032432434 })
> fava.publish(evt)

2026-09-03 08:27, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor.*

> we DO want nostr concepts on the … -- we want to favour that vocabulary, we want to avoid current-fava bullshit vocabulary (e.g. "receipts")

2026-09-03 08:44, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor*,
answering an agent's question whether to use the user's own Nostr words in the spec. *Adjacent*
([Product](product.md)): fava2 has no receipt type.

> we need a document on local first too
>
> it should be perfectly possible to be offline, publish a kind:1 p-tagging someone's pubkey
>
> the event becomes immediately visible (as unsigned if the signer is not yet available because we're offline) in observers that have filters matching the new event.
>
> Once we go online the publishing continues. Which might include all kinds of things like retrieving the p-tagged pubkey kind:10002 to get their list of relays (but this kind:10002 is just triggered by the outbox relay, not that publishing does anything to get it), connecting to the relay to publish it, handling relay authentication via the app policy if that's necessary, or handling connectivity failures with the destination relay, etc, etc. Again, all these things are not determined by the publishing code, they just might be triggered in their different local points that end up producing these types of effects.

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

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

2026-09-03 21:31, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Destinations arrive over
time, and each is sent to as it arrives (A10).

> would it be better to have like a "Cancelled" state instead of GaveUp? it could be Cancelled + reason like "user cancelled" or "attempts exhausted" or "authentication user rejected" or "relay restricted" or something like that?

2026-09-04 07:10, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. An idea. fava-publications has a
reasonless stop (A14) and the destination-local threshold in A12.

> the main thing I want to ensure with the overall architecture is that no single part of Fava can grow out of scope and derail things
> …
> i.e. if a publish fails because of X that should be of no concern to publish() [this is just ONE example of MANY], when whatever prevented the rest of the system from being in a state where a publish() can succeed, publish() should resume without it having to have ANY awareness of what was happening, all it knows is that it wants to publish eventX to relay1, anything outside that is completely irrelevant to it, but when eventX becomes publishable to relay1 then things proceed automatically (i.e. eventX gains a signature because the signer that was offline comes in and accepts signing it, or relay1 comes online, or we go online, or relay1 accepts our authentication, etc, etc)
>
> Again, this is just ONE example, but in prior attemtps publish() had gained knowledge of "is the relay autheenticated?" "do we need authentication from the relay?" "is the relay connected", "is the signer present?" etc etc etc …

2026-09-04 11:32, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`, typed as a `/goal`
objective (resent unchanged at 11:38). *Adjacent* ([Product](product.md)): the rule is general;
publishing is its example.

> the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate -- we can just construct the event change on top of the best-known version at the time of publishing and hope for the best

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. See
[editing replaceable events](#editing-replaceable-events).

> EventBuilder::new(1).tag(["p", bob]) =>
>
> consumers shouldn't tag things this way -- see if you find in tmp/ conversations how I explained that we want stuff like .tag(event) or .tag(author) or .tag(article) such that proper tagging can be applied (i.e. relay hints, p-tagging after tagging an event, a+e+p tagging when tagging a replaceable event, nip-22 tagging, etc, etc

2026-09-04 19:21, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980` (A22).

- An agent reported that the tagging directions were found in earlier sessions and that nmp had
  one builder `tag` call over taggable values and raw tags; the user answered "yes, that's correct"
  and had it recorded (2026-09-04 21:11, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`).

> we also need support for stuff like EventBuilder.reply(some_other_event) which prepares either a nip-10 reply for kind:1 or nip-22 reply for non-kind:1 events.
>
> as well as EventBuilder::repost(some_other_event) which produces a kind:6 or kind:16 repost event

2026-09-04 21:19, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Built as `reply` and `repost`
(A22).

> no, that's stupid, a signing request is ephemeral,. it either succeeds almost immediately or it doesnt mean anything

2026-09-04 21:30, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, rejecting an agent's plan to
persist a signing request's id and generation across restart. Nothing about signing is persisted
beyond the event itself (A20).

> that surface DX is too verbose, leaks too many details to app-level
> …
> fava.with_account(\<some-logged-in-pubkey>).publish(eventbuilder)
>
> or
>
> fava.with_account(\<my pubkey>).sign(eventBuilder)
> …
> * routing is always automatic *unless* the app specifies relays explicitly: fava.publish(builder.with_relays([relay1, relay2])) or fava.subscribe(Query(\<filter>....).with_relays([relay1, relay2]))
> * separating "ReadRelay" and "WriteRelay" as a type is kinda strange; doesn't the context tell us if we're reading or writing already? why separate it? …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The code is pseudocode.
Routed unless relays are given; how relays are given is [fava-scope](scope.md).

> 1. let's allow publishing to define what "published" means in some explicit way, and we default to "published to 2 relays or 100% of relays (in case only one relay was provided) and we publish to at least one relay" but maybe an app can say that published=done means "must be published to relay1, relay2 and some other relay".
>
> We don't need to overengineer this at all, it could be a simple as fava.publish().done_when(some_app_provided_function)
>
> or Fava::new().publish_settings({ done_when: some_app_provided_function })
>
> and simply we call some_app_provided_function with the current publishing state and the app decides when to say "yup, ok, this was published, thanks"
>
>
> 2. "explicitly empty relay set" => error -- empty relay set and a use_relays: true or .publish() is a failure, right?
> …
> 4. we don't need to overengineer this, but, if it's easy to implement, we could say that if an event will be published to relay 1 and the query could include results from that relay, the unpublished/unsigned event should be shown (i.e. publish to r1, query is NOT explicitly events form r2). If the query is no cached items then the event doesn't match (i.e. the publish queue store is a store after all) -- perhaps the name shouldn't be scoped({ use_cache: bool }), maybe it should be `from_stores: bool` …

2026-09-07 10:09, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, answering an agent's list of
open points. Item 1 is not met by master
([Requested, not met by master](#requested-not-met-by-master)). Item 2 is (A17). Item 4 is floated "if it's easy";
it is open in [fava-scope](scope.md) (A8 there); the user's later "that's always a YES!" (2026-09-19 07:25,
under [signing before publishing](#signing-before-publishing)) bears on it.

> 1. lossless list-edit conflicts => out of scope
> 2. group timeline refs => tell me more, what do you mean?
> 3. pagination => out of scope

2026-09-07 10:12, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, answering an agent's
remaining points. Merging concurrent list edits is out of scope (A24).

> "should publishing through a read-only session fail immediately" => yes, agreed. …

2026-09-07 10:22, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent asked whether
publishing as an account that cannot sign fails at once; the user agreed (A6).

> … 2. yes, we don't say "its done publishing" until we have a finished result from the routers, for example, in the case of outbox router it would be once we have an EOSE for the 10002 of the people we wanted to deliver to …

2026-09-07 10:32, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, confirming an agent's contract
point. A routed publication is not done while routers are still looking. Not met by master
([Requested, not met by master](#requested-not-met-by-master); [fava-routing](routing.md)).

> shouldn't modules or crates or whatever just say "I want to publish to relay A" that means there's a demand for a connection to relay A, whenever it's satisfied the publishing happens as a side effect of that relay being connected. When the publishing is done or abandoned for some reason (e.g. the user cancels the publishing) the demand for that connection is removed.
>
> It's up to the relay pool code to decide "we need to connect", "we need to disconnect"
> …
> I'm speaking in very course, directionally correct ways, what I'm saying is not to be taken literally, it's just how very very high level it should work. …

2026-09-09 12:30, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent*
([fava-relay and fava-relay-pools](relays.md)): a pending send is a demand on its relay, released when answered or stopped
(A12, A14).

> … why can't fava.publish() simply call onto fava-publications crate
>
> then fava-publications says
>
> fava.route(event) -> this returns something like a thing that emits results as they are signaled by the routing engine
>
> [on new route for the event publication] -> fava-publications does something like `let relay = fava.get_me_relay(destination_relay)` -> (which signals a demand for the relay, i.e. if we are not connected to it we might try to connect to it)
>
> [on relay becomes available (whether because it was already connected or because it became connected) -> fava-publications does something like `let publishOnRelay1 = relay.publish(signed_event)` -> returns a things that emits signals when the relay publication status changes
>
> might change to Success -> we mark that route of publication as successful
> might change to AuthRequired -> we mark that route of publication as "auth-required" and adds a [on relay becomes authenticated by event.pubkey] -> relay.publish(signed_event) again
> might change to Rejected -> we mark that route of publication as failed with whatever reason came back
>
>
> This is just a gross/coarse example, not to be taken literally.
>
> I'm just saying that RelayDocumentState, RelayReadPhase, RelayReadEnd, AccountsAuthenticationSigner, PublicationRouting, MaterializationState, PublicationsCondition ... pretty much NONE of this shit needs to exist!!!!!
>
>
> A crate says "I need this" (e.g. a route to publish, a route to REQ) and things react and propagate!!!! …

2026-09-10 08:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`, about an agent's account
of how the `fava` crate then translated relay outcomes into publication states. fava-publications calls
routing and relays itself; `fava` translates nothing (A10, A12).

> Yes!
>
> Notes:
> …
> 3. "  If two publications need the same event on the same relay with compatible access, they could retain one relay-publish resource and consume the same acceptance receipt. Different durable intentions do not necessarily require different network executions." => this is so irrelevant and so uncommon (i.e. publish event with id 1 twice on relay1 is idempotent) -- that this shouldn't be managed in anyway, KISS. No code needs to handle this since it literally has no effect. Whatever is easier, if we do fava.publish(event1) and get a receipt 1 and then 5ms or 5 days later we do fava.publish(event1) and we get receipt 2, it's completely fine. Again, doesn't require ANY special machinery. …

2026-09-10 08:35, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`, accepting an agent's
redesign of a publication as one complete operation (A25). The user's note 1 is under
[signing before publishing](#signing-before-publishing).

> $openspec-propose capture all these things we've defined. let's also $simplify and make things in a single $cohesive verb that fava-sign, fava-publications and all this shit receives for scoping things like:
>
> fava.scoped({ with_account: 'bobsPubkey' }).publish() …

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent*
([fava-scope](scope.md)).

> … fava.publish(....) -> fava_publications -> asks to receive routes on where to publish the event -> the router engine crate starts executing, ONE of the routers *MIGHT* (up to the app developer to choose which routers are used) use fava-router-outbox. This is a normal crate that DOES have access to ANYTHING an app uses, the event cache, ability to create subscriptions and execute them, receive info back, etc, etc. fava-router-outbox signals "I found a new route", the routing engine or whatever is called (if necessary, myabe fava-router-outbox just does something like routerInstance.new_route(\<route details>) and fava_publications adds that route to the list of relays where things are demanded to be published. …

2026-09-10 09:17, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> to be clear, publications doesn't name ANY router, it just says that it needs routes for the event, it doesn't know, but there could be 3 or 5 or 1 routers sending it results. publications knows NOTHING about whether there is 1 router or 5, whther there are fallbacks or not. it's completely irrelevant to it.

2026-09-10 09:20, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, clarifying an agent's
routing-engine proposal (A23).

> … I want you to pay particular attention to the "one leak breaks your rule" part.

2026-09-10 09:25, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`, typed after pasting
an agent's report as a `/prime-context` argument. The part the user pointed to: fava-publications stored why
each relay was chosen from a fixed list of router kinds. Removed (below, 2026-09-14).

> send a opus subagent to fix that hardcoded router types; the router should just declare the reason, which we should be
>   able to compile in/out (i.e. we might enable for debugging, and remove otherwise).
>
>   for example the outbox router might send, when it sends "publish x to relay1" something like source: "outbox" (i.e. the
>   name of the router), reason: "pubkey x tagged"

2026-09-10 09:29, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`. The user resent it at 09:30
as a draft to discuss first.

> 1. does this need a `Reason` type? can't it just be a string?
> 2. why that _legacy thing? I don't want any legacy bullshit
> 3. does it really need a RouterId? I thought this would a little thing, not something so complex, can't we keep this a lot more simple?

2026-09-10 09:40, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`, answering an agent's
proposal of a reason type, a legacy decoder for stored reasons, and router ids.

> … * router names shouldn't be hardcoded anywhere
> * no special forks should exist based on which router is active/inactive or providing results
> * ideally we would be able to have a very /simplify way of building in a way that allows us to see "this query had this part of its filter executed in this relay because router X said the following", or "we published this event because router X said that ....." -- no need to persist that information beyond runtime. ------ this stuff is very cherry-on-top and shouldn't add much complexity or code at all …

2026-09-10 10:31, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`. A publication keeps
no router names or reasons (A23); a runtime "why this relay" view is [fava-routing](routing.md)'s.

> "chose to keep them for now."? why?
>
> "Delivery policy. An unconfirmed send still ends as Stopped, and refusal reasons still aren't saved; DeliveryState has no field for them." => that would mean it's still unsent, pending, or whatever is the prior state. …

2026-09-10 17:53, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. A send the relay never
answered stays pending (A12).

> "Resending those just repeats the same failure." => if the relay rejects the deliver it's not "waiting" its not "stopped", it's rejected... and with a reason (whatever the relay said)
>
> "resend path" => simple, if we tried to write the "EVENT" into the websocket and the websocket died or whatever, whenever the relay reconnects that would fire off the sending in the exact same way. …

2026-09-10 18:35, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. A refusal is kept with
the relay's words; a lost write is sent again on reconnect (A9, A12).

> " Old Stopped records read" -- there are no old stopped records! there are no consumers of this shit you fucking retard!!!!
> …
> MaterializationState => WHAT??!?!?!?! FFS! this is completely irrespective of fucking publication! and oh my god what an insane bad name!!!!!! "materialization state", what does it mean? wow, that must be some quantum physics shit, right? no, it means an event is signed... aah, ok... great …

2026-09-10 18:52, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The rest of the
message is about relay read states ([fava-relay and fava-relay-pools](relays.md)).

- An agent then proposed a publication with its event, an error if signing failed, and one
  delivery per relay (`Waiting`, `Accepted`, `Refused` with its reason), with signer waiting in
  fava-accounts and local storage in fava-events, and no stopped delivery or owner-condition state; the user
  answered with `/opsx:propose` (2026-09-10 18:55, Claude Code session
  `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`). On master waiting is the absence of an answer (A9); a
  failed store write no longer stops the owner (A17).
- An agent asked to confirm that publishing fixes `created_at` so an unsigned event keeps its id;
  the user answered "that sounds good" (2026-09-10 21:09, Claude Code session
  `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) (A3).
- An agent asked whether a publication's change wait should end once the owner stops, since
  otherwise a screen waiting on one publication after a store failure waits forever, and also
  whether to merge a branch; the user answered "Yes. Merge." (2026-09-11 12:06, Claude Code session
  `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`), and the agent took the "Yes" as approving the change.
  On 2026-09-12 09:19 the user asked what "Publication::changed()reports the owner stopping" means
  (A15).

> I had talked to you many times about the concept of using fava.scoped(…) as a way to set stuff like
>
> Cache use true/false
> Hit relays bool
> Which relays to read/write
> Exclusively get results from those relays or any
> Account to be used (in case relays are/might need AUTH, or for publishing
>
> I think the store should use this same scope, as well as fava-events, fava-publish

2026-09-11 14:10, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent*
([fava-scope](scope.md)): publishing reads the same scope.

> … Also, cancelling a publish should be kiss. Stop sending to new relays (ie remove whatever demands etc that are not fulfilled yet) no need to do anything fancy or special

2026-09-12 09:19, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
loose-ends list that named cancelling a queued publication as agreed but not designed (A14). The
same message asks what the `Publication::changed()` item means.

> is legacy stuff still in the code?

2026-09-14 07:40, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`, about a decoder for
the removed relay reasons (asked again at 07:44).

- An agent then described removing the stored reasons, after which any store written before the
  change fails to load; the user answered with `/openspec-propose` "the removal" (2026-09-14 16:12,
  Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`) (A18, A23).

> … you say unsigned publications dont belong in fava-events -- where would you put them? …

2026-09-15 10:54, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. Answered by the user at 11:27
and 11:43, under [signing before publishing](#signing-before-publishing).

> ok, for now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc.... we might add the syntax sugar later
>
> Like the way I imagine this is that if I do fava.publish() (i.e. no .scoped()) then publish literally takes a FavaHandle with the default values, but .pbulish, sign, query, subscribe, etc, etc don't need to think about whether .scoped() or non-scoped() was used -- it's the same thing.

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. *Adjacent*
([fava-scope](scope.md)). Changes the 2026-08-30 16:11 `.with_account()` answer and the 2026-09-03 06:11 message.

Superseded for identity on 2026-11-02: "I am pushing back on the "only scoped()" for identity and
all that, so don't keep resurfacing it..." ([fava-scope](scope.md#who-acts-and-how-relays-are-used)).
Identity has its own door; the ruling still holds for relays.

> … fava.scoped({ account: bob, sources: { relays: [relay1] } }.publish(...) -> publish as bob in relay1
> fava.scoped({ account: bob, sources: { relays: [relay1], routing: true } }.publish(...) -> publish as bob in relay1 and in whatever else the routers say to publish to
> fava.scoped({ account: bob }.publish(...) -> publish as bob in whatever the router say to publish to …

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. *Adjacent*
([fava-scope](scope.md)): the publishing examples of the user's scope sketch.

> … NO!
>
> No exceptions; this is simpler, stop trying to be so fucking clever! if a thing is still running, it reacts to changes in the live relays, if its not live, it doesnt; stop trying to be so clever and adding exceptions to things

2026-09-17 14:44, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, rejecting an agent's rule that
a publish samples a live relay set once. *Adjacent* ([fava-scope](scope.md)): on master relay sets are
fixed values (A16 there), so a publication has no live relay input.

> … btw, I see your code sample has an WriteRelays -- if that symbol actually exists then we need to add another tracking item like the others and ensure that shit gets removed; there's no fucking reason for a fuckign symbol for "WriteRelays" vs "Readrelays" or something like that...

2026-09-17 15:25, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Removed; a publication keeps
its relay URLs and whether routing may add more (A10).

> publish with relays=false or empty on_relays and routing false should immediately error out for publication -- i.e. there's no point in saying .publish() when we have guarantee that the publication will never be sent anywhere -- there is "local-only" publication

2026-09-18 14:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, answering an agent's audit
finding. `PublishError::NoDeliveryPath` (A17).

> * signer encryption, nip46 support are not to be done yet
> * send an opus subagent to design publications+restart
> …

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. *Adjacent*
([fava-signer](signer.md)): no remote signer yet; publishing still treats signing as something that
may wait.

### Signing before publishing

> * publication should probably not even be invoked until a signature has been gathered; I guess that means there's a distinction between "I want you to publish this" (fava accepts taking care of publishing either an event or an event edit --> no signature needed, not even the full even might be knonw) -- and "publish this to relay x" (signature already provided) ---- not sure how to think about that part -- just instinct.
> …
> I do think Publication::current() saying "WaitingForSigner, Signing" is probably wrong and perhaps whatever state machine is taking care of "getting signature" can be exposed through Publication.
> …
> ok, maybe this is a pretty bad idea actually --- help!!!!

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`, reviewing an agent's
architecture. Unsure; changed by the messages below.

> … 1. "S[Digning-job phases belong inside Publications; retain intent, signed event and meaningful outcome" => I would say this belongs in a new fava-sign small simple crate that all it does is receive "a signature for this event is needed" and it signals when the signature is ready or rejected …

2026-09-10 08:35, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

- An agent then proposed revisions including that waiting for a signer and signing belong to
  fava-accounts (since removed, 2026-10-28) rather than a new crate; the user answered "update the spec" (2026-09-10 09:21, Codex
  session `01a084f9-a50f-7081-bf8f-e82609065468`). This changes the `fava-sign` crate idea:
  fava-accounts owned waiting and signing. The 2026-10-23 single-operation direction is A37.

> unsigned publications need to be included (i.e. I should be able to publish something while offline and see it as an unsigned event because my signer is not available right now) …

2026-09-10 20:28, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. This changes the
2026-09-04 instinct: a publication exists before its signature.

> … `Publications::unsigned` should likely not exist -- no, it should definitely not exist.
>
> someone, perhaps fava-events, just asks to fava-publications, in the same way it asks to whatever event cache exists "hey, I have this new observation thingy with this filter, what events do you have stored that match it?" it also asks fava-publications "hey, do you have a filter that matches this thing?" and when a new fava-publication happens fava-publications sends it to fava-events accept() thing, yes, even before its fucking signature arrives. …

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> … fava-events doesn't have "pending rows" -- it just has no rows. the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field you fucking motherfcuker, stop inventing bullshit that's not needed! its a fucking event!!!!! When a signature fucking arrives and the signed event is .accept(signedEvent) again, it would just be fucking delivered to the fucking observers that are interesetd in something that matches its fucking filter!!! in the exact same fucking way that a repleaceable event arrives and observers receive "this is a better version", when a signature arrives its just sent again with the fucking signature. …

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. The unsigned event is an
ordinary `Event`. On master fava-events stores only the verified signed copy; the unsigned event reaches
reads through [fava-subscriptions](subscriptions.md) (A21).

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

- An agent agreed there is one event level that every admitted publication enters at once, which
  signing and acceptance update in place and which `query`, `watch` and `subscribe` all
  read; the user answered "well simplify all this garbage, delete unneeded machinery -- don't leave
  shit behind" (2026-09-19 07:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`) (A21).

> fava.publish() is supposed to take an event builder and finalize it... and this should be based on an event builder...

2026-11-05, relayed by the orchestrating Claude Code session when asked whether `Fava::publish`,
which then took only an `Arc<Event>`, should change. Built as A43.

### Storage and retention

> once the write intent has been executed across the relays it was meant to go to (including a GaveUp because one of the relays was not reachable, etc) it should be deleted
>
> I think
>
> but feel free to push back

2026-08-15 09:24, Codex session `01a004ac-cef7-7510-9b86-60f16261e891`. *Predecessor*, answering an
agent's recommendation to keep an edit only while its write is unresolved. Floated ("I think …
feel free to push back"): a finished write is deleted; on master nothing is (A19; [Requested, not met by master](#requested-not-met-by-master)).

> about persistence_fault => tbh, you are spending so much time, and so much machinery, around designing when there's a write issue in the database -- to be honest, I don't care about any of this -- if the design, any design, can be simplified by loosening these "write" guarantees, that would be VERY GOOD. /simplify

2026-08-18 20:16, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*

> this is 100% not needed. 100%. Complete deletion. Any type of "persistence error" is completely fine to just lose the data.

2026-08-18 20:29, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.* On
master a store failure after admission loses that write and the owner carries on (A17).

> … none of that is important to be retained or rescued or any of this shit -- simplification would be a lot better rather than complexity to not lose "on which relays do we need to publish this event?" or something like that

2026-08-18 20:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor*,
answering an agent's point that progress after acceptance can be derived again.

> no, the offline-first part *is* needed, stuff like that *is* important, what we dont need to obsess over is this "faulty disk protection" and shit like that

2026-08-18 20:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*
Narrows the message before it: surviving offline and restart is needed; protection against a
faulty disk is not.

> I honestly think NONE of the publish queue should be on a database, it should literally just be a json file or something like that where we keep the events that still haven't achieved "terminality" -- I don't know, it should just be simple

2026-08-18 20:36, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.* An
idea.

> … and before adding a bunch of crap like all these "fail safety" bullshit, I want to be asked whether it's worth it or not (with enough context to actually make the call)

2026-08-18 20:39, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*

> can't we keep the unpublished events in something simpler than the redb thing? usually its just a handful of events, not this massive database of indexed things, lmdb and all that shit

2026-08-19 08:34, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.*

> … The transactional guarantee of "publish this" is NOT needed.

2026-08-19 08:37, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.*

> … I didnt say kill durable publish; I'm saying I don't think it MUST be stored in a redb if something simpler would ddo the job  -- all we need is to write it somewhere durable, but those items should always just be in memory; unpublished items should typically be very very little, even if the user is offline for a week they won't publish more than a handful of events anyway …

2026-08-19 08:41, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.*
Publishing stays durable.

> redb doesnt NEED to go -- I'm just saying that I dont know if its justified -- it's a research task.

2026-08-19 08:44, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.* Whether
the durable store is redb was open; closed 2026-09-30 (below, A18).

> all those attempt tracking for publishing, most of that is completely yagni that doesn't need to be tracked either

2026-08-19 08:50, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.* The
publication record keeps no attempt history; A12 uses only a live send's count for give-up.

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless -- there's literally nothing to be migrated so what's the point of testing how they perform under seeing a schema that will never be seen? those tests and, if there is any, the code that ensures that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor*, about
the durable write store. At 17:58, answering an agent's question on what happens to the store's
schema check and its mismatch test, the user picked "Keep it (Recommended)" over "Delete both". This
changes the 17:54 message for that check. The 2026-09-01 messages below drop schema versions and
the 2026-09-06 goal forbids compatibility code, but neither names the schema check, and a check
that refuses an old store allows no compatibility; whether "Keep it" was withdrawn is not settled
(A18, open; [Verification](verification.md) A16).

> … I said no more schema versions -- it's all version 1 until any of this crap is usable! very far from it

2026-09-01 14:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Predecessor*,
answering an agent's plan to bump the stored receipt format with a read path for the old one.

> no adapter needed for publishing queue storage; the lack of providing a storage adapter for events means no events can be stored

2026-09-04 09:26, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, answering an agent's question
whether events persist in the first version; the agent then wrote that fava-publications owns the database
directly.

> "Publications owns redb directly—no publication storage adapter" ?
>
>
> does that mean that they are publishing queue always writes to redb directly? that's a massive coupling

2026-09-04 09:34, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. This changes the 09:26 answer:
publishing writes through a storage adapter, not to a database directly (`PublicationStore`, A18).

> this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`, typed as a `/goal`
objective. *Adjacent* ([Product](product.md)): the stored publication format has no version and no
migration (A18).

> and what happened to fava-publications-redb?

2026-09-06 19:13, Pi session `01a0770e-b399-77cf-b8bc-16f98cb29cad`, after an agent reported
deleting the account persistence crate at the user's request. It was kept.

> 1. I don't like "publications store", it's not so precise; it's more like "unpublished queue store"
>
> 2. I think I prefer .routers([ router1, router2... ]).stores({ event_cache: ...., unpublished_queue: .... }) …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, reviewing an agent's API
exploration. At 08:58 (below) the user proposed "PublishQueue" instead. Master still says
`PublicationStore`; that remains the domain contract's name (A18). How stores are passed to `Fava` is
[fava](fava.md)'s.

> 1. `outbox` doesn't work because it conflicts with the outbox router. Outbox is a well-known term in nostr. How about "PublishQueue"?
> …
> to settle:
>
> * the publishing storage doesn't need to keep perfect delivery history forever, we wantt to keep the stuff that is unpublished (until the app explicitly removes it for example), and for stuff that has been published we can just keep a receipt in memory that doesn't surive restarts. We should probably provide a signaling interface or something like that so the app can show a button that shows events that are waiting to be published and an itnerface for the user to go in and see what's going on with the publishing of the events and do soemthing about each event.

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, answering an agent that had
proposed the name "outbox". Master keeps every publication durably and has no removal (A19;
[Requested, not met by master](#requested-not-met-by-master)); the list and its change signal exist (A16).

> … * publish queue's store adapter should also serve as a cache, i.e. if I publish a kind:1 while offline and I have an active subscription, my unpublish kind:1 shouldn't be in the event cache because it might not even be signed yet (remote signer for example), but it should be in the unpublished store so that the store can also provide matching events for a subscription

2026-09-07 09:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56` (A21).

> … 3. nothing that was indicated to be deleted should remain with an exception, just fucking delete whatever is there, if I said that "fava-publications-redb." shouldn't exist or whatever the fuck I said, then why are you still keeping fava-publications-redb somewhere? /wtf …

2026-09-23 11:21, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`, answering an agent
whose check for deleted event-store crates exempted `fava-publications-redb` by name. No earlier
message of the user's says `fava-publications-redb` should not exist: a search of every fava2 and
predecessor message for `publications?-redb` finds two questions (2026-09-06 14:11 and 19:13, the
second quoted above), this message, and three messages whose mention is inside pasted agent text.
The crate remained on master until the next message.

> publications has a redb adapter??? I don't want that, I want a fucking very simple little nothing file that keeps this kind of stuff, not some lmdb shit

2026-09-30. This closed the redb question in favor of JSON. The 2026-10-07 correction moves JSON
encoding and files into the separate per-publication adapter (A18).

### Editing replaceable events

> … 1. ALL replaceable events:
>
> a. all of them (kind 0, 3, 1xxxx, 3xxxx), I think, have some kind of "dont fuck it up in case we find that we were editing old data"
> …
> which makes the followlist automatically support action-based item addition/removal, meaning, even if we go online later and find that there's a newer version of the kind:3, we would  not publish our version (which would destroy state published somewhere else while we were offline), it would just add the atomic edits.
> …
> (obviously there's nothing SPECIAL about the kind:3, all this functionality must be provided by the underlying primitives, the follow/unfollow stuff just inherits it for free).
>
> I'm using "save()" as stand-in, I don't know if that should be publish() or something else; all of this is just pseudocode, use your own judgement, don't overfit to my pseudocode.

2026-08-12 09:35, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. *Predecessor.* Offline edits
of any replaceable event are kept as edits and applied again to a newer version found later.

> I want to kill the semantic operation shit; it's way too soon to have that complex machinery

2026-08-19 08:31, Claude Code session `ac763faa-e424-46bd-98ec-be824f7ac4aa`. *Predecessor.* This
changes 2026-08-12: no edit machinery now.

> no, delete the semantic shit -- I changed my mind and already told the other agent and it has already been deleting semantic shit

2026-08-19 09:03, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.*

> I still want all the stuff, cross platform, delta based publishing (i.e. "follow bob" example), but the current codebase is severly broken

2026-08-19 19:35, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor.* The same day:
edits are still wanted as a product feature.

> … Let's ensure that the spec also captures that we want stuff like a crate that is able to provide this nip02.follow(bob) or nip29.bookmark_group('groupid', ['relay1']) / nip29.bookmark_relay('relay2') and the antagonist .unfollow, .unbookmark_...() and other fucntions like that, or nip65.add_read_relay() or blossom.add_media_server('https:///...') and that building this functions should be built using primitives of the delta publishing thing that captures the intent and then each module (nip02, nip65) can navigate *how* to apply these deltas.

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor.*

> add the edit parts where we can save stuff like let follow = bob.follow(alice); fava.publish(follow) and if we find in relay3.com a newer kind:3 bob had published we can add alice's pubkey to THAT newer event and publish it again to all the relays we had intended to publish, including the created_at mgmt stuff

2026-09-03 08:24, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Predecessor.*

> the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate -- we can just construct the event change on top of the best-known version at the time of publishing and hope for the best

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. This is what holds now: an
edit is built on the best version known when publishing and published as an ordinary event (A24);
rebasing onto a newer version found later is wanted eventually and not built.

### Unsourced

These appear in the agents' standing-rules list as the user's decisions, but no words of the user's were
found for them: a search of every fava2 and predecessor message for `first answer`,
`never sent again`, `sent again`, `depend on the cache` and `cache keeping` finds only an
unrelated "sent again" (2026-09-15 11:43, about a signature arriving). They stand as agent decisions (A11, A21) until the user confirms them.

- A relay's first answer settles a delivery; it is never sent again.
- fava-publications never depend on the cache keeping an event.

> local events should only qualify if they want to publish in that relay when exclusive_relays is set -- send a subagent to $openspec-propose it

2026-09-30 13:38, Codex session `01a0f256-4726-7020-b8c7-d2b56c07d1e2`. Adjacent (scope,
subscriptions): retained delivery intent determines optimistic membership in exclusive reads.

> 1. yes, the publication should just persist advances in state, but once it becomes terminal in some way we don't keep persisting it
> 2. ok, not sure what you mean but ok
> 3. err on the side of deleting checks; these checks are too stupid and trying to protect across boundaries they dont own... i.e. fava-publisher shouldn't set a bunch of things on the event payload when the event builder crate is in charge of that shit, if it has to set the .pubkey fine, but it should do a bunch of bullshit, ... whoever calculates the event id thats it, we don't need to recalculate to check it, nor manipulate tags or shit, or if a signature is requested from a signer fava-publisher or whatever shouldnt be doing a bucnh of extra checks... this is all too stupid. fava-publisher or whatever is called should just say "I need a signature from signer bob for this payload" and whenever the signature comes back it carries on with whatever is next
> 4. cant we just have like different tokio channels for whatever of this bullshit is needed? like for example if the app wants to render a list of relays that an event was published to as they are published there it could just "connect" to that broadcast of that publication if it wants to receive an event-driven notification? I have no idea if this makes any sense at all or is rust idiomatic, I'm just pointing at the fact that how this is designed is completely up for grabs and should be as simple as possible; all complexity should be justified
> 5. yes, that sounds like it should be completely simplified

2026-10-01 08:47, Codex session `01a0f28b-b64c-79b0-99bd-da5d5317a8bd`.
Reply to a publishing-flow review. Item 1 replaces the 2026-09-07 published cutoff with
terminal in any way. Item 2 answers per-publication advancement instead of broad coordination,
with startup enumerating unfinished work once. Item 3 assigns construction and signature work
to their owners. Item 4 floats channels but selects no API. Item 5 answers deleting the routing
description copied from the retained event and the separately stored event author.

> send a subagent to do it and land it and tell me which one is next

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
Authorization to implement and land the publication-to-router simplification above (A23).

> routers might sometimes be able to tell immediately the routing, sometimes with a lot of latency; results need to be able to be provided as they arrive without waiting for one set completion -- both for read/writes
>
> for example, if I publish an event p-tagging alice and bob it would need to be published to a subset of my write relays and alice and bob's read relays, maybe the outbox router has in an in-memory LRU my own write relays, so it can tell that immediately. alice's relay list is not in memory but it's in the cache, so when it queries fava-subscriptions for kinds:[10002], authors:[alice,bob] the 10002 of alice comes immediately served from the cache, so it coems quickly. Bob we don't have so maybe it needs to REQ on the outbox-configured relays, so it will be far slower than the other two.
>
> Just because receiving the 10002 of bob is slow doesn't mean we need to hold up the publishing to my write relays or the selected alice's read relays

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
Clarifies incremental delivery: slower recipient discovery does not delay sends to destinations
already found. The cache arrangement and relay subset illustrate the timing, not new storage or
selection requirements (A10, A13).

> > Persist unfinished publications only
>
> this should be up to the adapter that's used to persist this kind of stuff. fava-publications shouldn't know/care about what's the algorithm/storage that keeps this information. We should, initially, have a simple fava-publications-store-json that saves a $app-provided-path/<publication-id>.json with the status -- when something is terminated we can either delete or do some type of period GC on those files or something -- KISS, we dont need something super complex, we just need to ensure that a storage concern/details doesn't muddy the waters of the fava-publications crate (or whatever that existing crate is called)
>
> > Let Scope compute publication relay selection
>
> Yes, good catch; exceptions/leakage or almost always signs that something wasn't properly done.
>
> That said, the example for on_relays/exclusive_relays for the publication flow doesn't make sense: if I do something like `fava.scope( on_relays = { A, B }, exclusive_relays = { B, C }).publish(event)` we should just ignore on_relays and publish to what's on exclusive_relays. Meaning, if the publish has on_relays and no exclusive_relays, we publish to  on_relays and to wherever the routers say. If we have exclusive_relays we dont ask for any routes from the routers and exclusively publish to wherever exclusive_relays says, regardless of what on_relays says.
>
> makes sense? lets make sure this is $cohesive -- if I'm getting something wrong let me know, don't just blindly comply.

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Storage representation and terminal file retention belong to the adapter. Deletion and periodic
GC are alternatives the user offered. The initial adapter is `fava-publications-store-json`, with
an app-provided directory and one `<publication-id>.json` per publication. The publication `Scope`
correction replaces the prior intersection design: an exclusive set is the complete destination
set and disables router requests; otherwise explicit relays supplement incremental routing.

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Publication work uses fava-scope's resolved destination policy. Discovery still has its own pending
state for incremental delivery and restart; that fact is not a routing configuration flag.
fava-scope derives relay selection for fava-publications directly; its routing configuration parameter
and the copied owner options are removed ([fava-scope](scope.md) A18, A19).

> The Restoration and the "three cases"... all that stuff is so unnecessarily complex imo; "body was admitted before it was written", "body is signed but its first admission never completed", "body has no signature yet" ---> this is so clearly overly complex design, why is there even a `Body` type or a `Body::Unsigned` type at all???! It's idiotic; this is just a fucking event with or without signature. That's it! All this "protected against a crash between persisting the intent and admitting! Jesus christ, so unnecessarily complex! Why can't it just be:
>
> 1. fava.publish(....) -> app requests publishing something
> 2. fava's publishing store adapter saves whatever event we received (i.e. signed, unsigned, whatever) to disk, returns the publication id
> 3. say a few seconds later a signature arrives, fava sees the signature coming and will persist it, or routing results arrive and will persist it in the file, if it crashes when it was about to write that then, whatever, next time the app restarts it will see the unpublished event without a signature, or without the routes that were received, and it will simply resume the publication process from where it was left off (i.e. needs to get the signature, or routing, or whatever).

2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. A `Body`/`Body::Unsigned`
type and a three-way restoration split are an unapproved draft's own proposal, not a requirement.
On restart, load the saved event and progress and resume missing work: signing, routing or
unsettled sends. The example adds no separate admission-proof phase or crash-position taxonomy.
Offering a restored event for observation does not authorize rechecking the builder's id or our
own signer's signature ([fava-events](events.md), [fava-signer](signer.md)). A20's historical admission
wording must not be used to reintroduce that machinery; the replacement interface remains unapproved.

> 1. is RelayFact really needed? the intended bool is kinda redundant; if it's in the EventRecord as a relay and has a observed_at of null, then obviously that means it is inteded to be published, isn't it?
> 2. this `Report` thing is kind of a clusterfuck imo:
> * Intended -> not needed, just call passing the event, the relay and observed_at: null, when it is accepted call again with observed_at: now()
> * Observed -> why? the publisher does have the event, so it doesn't need to just send the id, otherwise, for example, if this is the first time the event is stored by the cache and all we're giving it is the id then the event cache won't have the event to keep it even though it knows the event is in some relay and that the event should be stored! absurd!

2026-10-12, current conversation. This rejects the redundant bool and id-only forms. The concrete
direction is a full-event relay update with optional observation time; it does not select a
`Report` API or any broader update interface. The optional observation time and the "no time means
intended" reading are replaced by the 2026-10-23 answer below (A38).

> … why? we should not persist the "inteded for relay x" on the cache; on the event cache we only associate event<>relay with where it was published ("EVENT" responds with OK=true) or seen (i.e. event returned on a REQ).
>
> fava-publications keeps its own list of "publication x is intended to go to relays x,y,z" and that's how an app can tell "to which relays will this publication be sent to?"
>
> I don't think there's much use to keeping "at what timestamp did we know relay x saw event y?"; not that I oppose keeping it, but it's not a requirement at all

2026-10-23 19:57, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`. fava-publications owns
the intended relays (`targets`); the event cache keeps only relays that accepted or showed an event
as confirmed provenance ([fava-events](events.md) A51). The 2026-11-09 approval below adds a
separate temporary cache association for current intentions.

> that's wrong, publications cache:off means nothing, cache:off just means "don't read from the cache" -- if an event is correctly published to a relay, even with cache:off in the scope, the event should be added to the cache.
>
> in that example both an observer and the cache should have version 3 (once the event is published to a relay).

2026-10-12, current conversation. Successful relay publication caches the full event; the
publication's cache-read setting grants no write exclusion.

> 3. I really dont care about what happens when saving publication progress... whatever is simpler/requires less code... it's such a stupid mundane detail I dont care one way or the other
> 4. per destination give-up. we give up on a destination when it has explicitly rejected the publishing (i.e. we were able to talk to the relay and the relay rejected the event), for relays we can't connect to we give up on that relay after a) the same publication worked on other relays (i.e. we were able to connect to other relays and publish to them) and we have attempted 20 times to publish to that relay. -- this should be a local concern anyway so we can refine the "give up on unreachable relays" later.

2026-10-14, current conversation. Give-up is a fava-publications decision about one destination, not a
relay refusal or an intent-wide failure. The local live send work counts real relay connection
attempts, rather than route wakes or polling; the count is not persisted. Admission still reports a
failed first save; later saves are best effort so the in-memory intent keeps advancing.

> … my question is: $wtf does add_source even exist? the event cache and publications as sources of events are known... so why have it as this runtime thing that's added at any random time? this seems unnecessary flexibility

2026-10-16 12:10, Codex session `01a1449d-0b92-7c62-99df-2a257ea22b1c`. The user challenged
runtime source registration as unnecessary flexibility; the current adopted removal plan below
settles the bounded implementation.

> and what on fucking earth is "AttachedIndex" what the hell is all this garbage??!?!

2026-10-16 12:10, Codex session `01a1449d-0b92-7c62-99df-2a257ea22b1c`. The user challenged
the arbitrary attached-index example.


> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-17, current conversation. The user adopted the supplied "Remove runtime event-source
registration" plan. fava-publications continues emitting full records through the ordinary input,
without a read-only source requirement.

### Event-flow decisions

> … when seeding, fava-observations asks fava-events for events matching the requested filter, fava-events retrieves from the event cache and the publications. … fava-publications would have to have something like it, but since it would have a lot less events (i.e. those whose publishing hasn't completed yet) …

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Unfinished
fava-publications supplies matching ordinary records for backfilling; the cache supplies stored records.
The synchronous input choice describes the earlier implementation. The later nonblocking
producer outcome and target fava-events worker are recorded in [fava-events](events.md) A40.

> update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Target documentation only; durable publication ledger behavior remains with this owner.

> stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

2026-10-20, current Codex conversation; exact UTC time and session identifier unavailable.
fava-publications' matching operation is `query(filters)`, equivalent in shape to the cache's.
Its own retained-publication eligibility remains unchanged. The user authorized the narrowed
plan with “Implement the plan.”

### Type rename

An agent proposed renaming five owner types the way `Events` became `FavaEvents`, among them
`Publications` → `FavaPublications`. The user agreed:

> fix them via subagents

2026-10-21, current Codex conversation; exact session and time unavailable. The Rust type
`fava_publications::Publications` is now `fava_publications::FavaPublications`. This renames the
type only; behavior is unchanged.

### Silent loading

> no, that's not fucking up to publications to decide how deletions work ffs! IT MUST NOT FUCKING REPLAY SHIT!

2026-10-21, Codex session `01a158aa-6037-73b3-b9e8-5d2c70cd8ccf`; exact message time unavailable.
Replaces A8a's agent-selected restoration replay; fava-events interprets publication records
through its ordinary query path.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

> "relay facts" is another stupid fucking bullshit term

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The wording correction and illustrative event shape are recorded in
[Product](product.md#event-terminology).

> 1.1. either ask me or resolve the inconsistency of publication persistence.

2026-10-23, current Codex conversation; exact UTC message time unavailable. The inconsistency
was the JSON adapter retaining terminal files while A19 selected immediate deletion. A33
reconciles the implementation with that existing decision and the user's 2026-10-07 adapter
ownership ruling; it introduces no new retention option.

> Yes, one async signing operation; we might revisit this in the future but for now a single async signing. Same approach: update the relevant crates README with the proposals per $write-readme and do the same subagent re-review as for point 2.

2026-10-23, current Codex conversation; exact UTC message time unavailable. Adjacent: publication
delivery uses the same signing operation as app-facing signing. A37 records the reviewed input
distinction, preserving the user's fixed-event identity and construction-ownership requirements.

### Live publication progress

The assistant proposed live publication progress covering waiting for a signer, signed events
and signing failures; per-relay pending, accepted and rejected delivery; and completion or
cancellation. The proposed sequence was a README/API proposal and independent review, followed
by implementation through fava-publications, the scoped fava API and the existing demo. The
user answered:

> go ahead

2026-10-24, current Codex conversation; exact UTC message time and session attribution
unavailable. The API spelling and runtime-state mechanism below are agent choices within this
approved outcome.

> it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like

2026-10-26, current Codex conversation; exact session and UTC message time unavailable.
*Adjacent*: [fava-event-builder](event-builder.md) owns the DSL and finalization into the event
that `fava-publications` receives. Id calculation remains in `fava-primitives`.

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-27, current conversation; exact session and UTC time unavailable. The plan, an agent's,
which the user directed be implemented, has unsigned publication signing forward the record's scope
account to `FavaAccounts::sign`; a scope without an account yields `NoAccount`, and neither the
event's author nor the current account supplies one. The 2026-10-28 ruling (below) changes this: an
unsigned event is signed by the signer of its author (A37).

### Signers belong to scopes

> we would expect publications that have a signer need on a signer that is not available to just sit there with a "signer for x unavailable" type of error or something

> Don't we always know the public key that we want to publish something with?

> I do care about republications of other people's events.

2026-10-28, current conversation; exact session and UTC time unavailable. The full set of words is in
[fava-signer](signer.md#signers-belong-to-scopes). An unsigned event always has its author, so the
signer to use is the signer of that key; a publication whose author has no signer sits with
`SignerUnavailable(pubkey)` (A37, A40). Republishing other people's events is yours to do, so the record keeps the publishing account apart from the author (A41).

### Optimistic reads restricted to relays

> … we also need to be sure that new routes are added into this associqtion mechanism as they stream in from the router when routing a publication

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message times
unavailable. The first is the final sentence of the schema-sketch message, quoted in full in
[fava-event-store](event-store.md#optimistic-reads-restricted-to-relays). The second approves
separate intended associations in the shared cache's memory, with fava-publications remaining
the owner of the plans and forwarding changes as routing and delivery progress. This extends
the 2026-10-23 confirmed-only handoff rather than persisting intended relays as sightings.

### Drop-triggered delivery teardown

- An agent noted that tearing down `fava-publications`'s detached delivery tasks when `Fava` drops
  was still outside the routing teardown work and offered to track it alongside the publications
  durability work; the user agreed ("yes", 2026-12-03 10:38, Antigravity session
  `bd09f2b9-fa71-49fb-9960-3656d021cba5`). Answered by A45.

### Drop signers immediately after signing

> like I think how ndk and rust-nostr do it would make more sense; a signature is gotten, then, once we have the signature we shouldn't need the signer at all anymore; if there's a need to nip42 auth to the relay that would be a concern of the codepath that deals with nip42

> propdrilling the signer for the auth is fucking insane! the auth policy should take care of that!!!

> ok, let's go this simplified route -- this does mean that an app cannot show why an event hasn't been published yet (i.e. waiting on relay to connect, waiting on authentication, etc) -- but that's an ok trade off until we need it if it simplifies things

2026-12-06, Antigravity conversation (exact UTC time unavailable). Answered by A37, A40, and A41.

## Assumptions

- A45. **Drop-triggered delivery teardown (2026-12-03; implemented).**
  `FavaPublications` consolidates its shared state behind a single `Arc<Inner>` owning a top-level
  `shutdown: CancellationToken` cancelled synchronously in `Inner::drop` (lock-free and requiring
  no Tokio runtime, preserving `FavaPublications::open`'s non-runtime contract). Per-publication
  cancellation tokens are allocated as children of `shutdown` (`shutdown.child_token()`), so
  explicit `stop(id)` cancels only that publication while `Inner::drop` cancels every in-flight
  delivery task. Spawned delivery tasks, `signed_event()`, and the panic-safe `DeliveryGuard` hold
  only `Weak<Inner>`, upgrading around synchronous state transitions (including reading `Delivery`
  transiently when opening routes or starting sends) and dropping `Arc<Inner>` before every
  `.await`. Using `biased;` `tokio::select!` with cancellation first, drop-triggered shutdown
  exits every active delivery task promptly — aborting `sends` and `replies` `JoinSet`s and
  dropping `Route`, `SendHandle`, `SendReply`, and `SignerFuture` / `Arc<dyn Signer>` handles — so
  `FavaPublications`, `FavaRouting`, `OutboxRouter`, `FavaRelayPools`, `FavaEvents`, and
  `EventStore` tear down cleanly. Drop-triggered shutdown stops only in-memory delivery: it never
  sets `PublicationRecord.stopped = true`, never calls `PublicationStore::save()`, never deletes
  persisted records on disk, and invokes no `on_stop`, `on_event`, or `on_intended_relays`
  callbacks, so reopening `Fava` or `FavaPublications` against the same `PublicationStore` resumes
  unfinished publications normally. Externally held `Live<PublicationState>` handles continue
  reading their last snapshot and observe `changed().await` closing cleanly without retaining
  `Inner`.

- A44. **Current intentions feed the shared cache (2026-11-09, user-approved design).**
  fava-publications supplies complete replacement sets of current intended relays per event.
  They are the union of unanswered targets across that event's unstopped publications, so
  stopping one publication does not withdraw another's intention. Publish, newly discovered
  route destinations, answers and stop update this projection. A refusal removes that relay's
  intention; acceptance supplies confirmed provenance once from `fava-relay` (emitted before
  `SendHandle` wakes, so confirmation enters `fava-events` before intention withdrawal) while
  manual `answer(...)` and `restore_events()` still emit through `on_event`. Retry wakeups
  observe the publication's own `Live<PublicationState>` receipt rather than a separate watch
  channel. An unreachable relay stays intended while its destination remains unanswered. New route targets reach the ordered
  cache handoff before their sends start. `targets` remains the durable destination history;
  the current intended set is derived from it and `answers`/`stopped`, not a second plan owner.
  Stopping requests the existing event undo only when no other unfinished publication of that
  event remains. The shared cache's in-memory projection is initialized from unfinished loaded
  records before routers and delivery resume; `open` itself remains silent. Confirmed relay
  associations stay distinct and survive intention removal.

- A39. **Live progress (2026-10-24 agent API decision; implemented 2026-10-25).** `publish` continues to
  return `PublicationId`. The sole `publication(id)` read returns
  `Option<Live<PublicationState>>`, with public `record: PublicationRecord` and
  `signing_error: Option<fava_signer::SignError>` fields. The live state contains the owner's
  canonical record; there is no second mutable record or independently maintained progress
  copy. Callers receive read-only snapshots. Each changed state is committed before readers
  are notified, outside the records lock; ordinary fava-live change signals mean reread the
  latest state. Progress includes target additions, routing completion, signatures, errors,
  new relay answers and stopping, separately from A38's narrower event callbacks.
  An unstopped event with a missing signature and no error is awaiting a signature, including
  an active signing call. Pending targets are those with no factual answer. Answers retain the relay's exact
  message. A signing failure ends the current attempt and is runtime-only; the durable record,
  `PublicationRecord::is_terminal()` and the adapter retention policy remain A33. The view
  remains available for actual later changes, including factual answers after stop. This
  replaces the earlier copied getter and A7's open error-interface choice without adding
  retry or a delivery-success threshold. The separate configurable `published()` outcome
  requested in A13a remains unimplemented by this slice; durable terminality does not stand
  in for that success policy.
  Reassembling delivery through the existing `start_delivery` clears a previous runtime error
  only when a new unstopped attempt starts.

- A38. **Confirmed provenance delivery (2026-10-23; see [fava-events](events.md) A51),
  extended by A44's intended associations.** `PublicationRecord.event` is the `Arc<Event>`
  (it was an `EventRecord` with a relay map). `targets` holds the intended relays and `answers`
  the confirmations, so the duplicate relay map is gone; `accepted_relays()` lists the relays whose
  answer is `Accepted`. `FavaPublications::publish` and `Scoped::publish` take the event alone.
  The record emitted to fava-events is `EventWithRelays { event, relays: accepted relays }`; on
  publish the relays are empty. `change()` emits only on publish, on signing and on a new
  `Accepted` answer. Target additions and refusals also update current intended associations
  through A44's separate handoff. A stopped publication emits an event only when its `answers`
  hold an `Accepted`. The publication JSON format changes with no compatibility code. An app asks
  `targets` "to which relays will this publication be sent?"; the shared cache keeps only the
  current intended-relay projection for admission.

- A37. **Who signs and immediate signer release (2026-10-28; reconciled 2026-12-06).** An unsigned
  event is signed by the signer whose key is its author (`event.pubkey`). The signer is asked once,
  directly (`Signer::signature(&event)`, so id and author stay fixed); the signature attaches to
  that same author, fields and ID, and the result replaces the retained event. `publish` of an
  unsigned event takes that signer from the publishing scope: with no scope signer it fails with
  `PublishError::NoSigner`, and with a scope signer that is not the author it fails with
  `PublishError::SignerMismatch { signer, author }`, immediately and before anything is saved.
  Once `Signer::signature(&event)` resolves (with a signature or a `SignError::Signer` refusal) and
  the state update is recorded, `fava-publications` drops the per-publication signer immediately —
  before relay delivery completes — and `stop(id)` also drops any held signer immediately. A signed
  event needs no signer and never retains one. A signer that cannot answer yet leaves its sign
  request pending, and the publication waits on it with no timeout.
- A40. **Signers after a restart (2026-10-28; changed and built 2026-11-02; reconciled 2026-12-06).**
  The signer of an unsigned publication lives in memory beside its record only while signing is
  pending or in flight: from `publish`, or after restart from
  `FavaPublications::bind_signer(signer)`, which `Fava::log_in(Session::Signer(..))` calls.
  `start_delivery` and `Fava::new` take no signers, and there is no account-wide bound-signer cache
  in `fava-publications`. `bind_signer` binds the signer solely to unsigned, unfinished
  publications by `signer.public_key()` that have no signer of their own and no
  `SignError::Signer(..)` refusal, then resumes each; `resume` returns early when a task is
  running, so the call is safe to repeat. Eligibility checking and insertion run atomically under
  `records` -> `signers` lock ordering so a concurrent `bind_signer` cannot overwrite an in-flight
  signer or re-insert a signer for an already-signed or stopped publication. With no signer bound
  (nobody logged in) the record stays saved and unsigned and the state shows
  `SignError::SignerUnavailable(pubkey)`. Nothing is taken back: an unsigned publication already
  bound keeps its signer through `log_out` until signing settles or `stop(id)` runs.
- A41. **The publishing session (2026-10-28; renamed from `account`, built 2026-11-02; reconciled
  2026-12-06).** `PublicationRecord.session: Option<PublicKey>` is the publishing scope's session
  key. It is persisted and forwarded directly to `FavaRelayPools::relay(url, record.session)` and
  `Relay::send(event, record.session)` as the acting account (`Option<PublicKey>`, never a signer)
  for NIP-42 AUTH ([Authentication](authentication.md) A4, A12, A19). It can differ from the event's
  author: republishing someone else's signed event is done as your own account. The record stores
  nothing else of the scope: whether routers run is already `routing_finished` and the destinations
  are `targets`.

- A43. **Publish takes a builder or an event (2026-11-05, agent design of the user's ruling).**
  `Fava::publish` and `FavaPublications::publish` take `impl Into<Publishable>`, the
  `fava-event-builder` enum `Builder(EventBuilder) | Event(Arc<Event>)`, the two input kinds of
  2026-08-17. A builder is any `EventBuilderExt` that is `Into<EventBuilder>`: an `EventBuilder` or a
  protocol crate's draft such as `fava-profile`'s `Profile` or `fava-follows`' `FollowList`. An
  `Event` or `Arc<Event>` is published as it is, id and signature kept, so republishing someone's
  signed event (2026-07-28) and `fava.publish(fava.sign(builder).await?)` (2026-09-03 sketch)
  keep the signature. The `EventBuilderExt` bound keeps `&Event` out: `EventBuilder: From<&Event>` derives
  a new event (event-builder A19), so `fava.publish(&event)` would silently re-author what one
  `&` away is published as it is; it does not compile, and deriving is written
  `fava.publish(EventBuilder::from(&event))`. The enum lives in `fava-event-builder` because the
  blanket conversion beside `From<Event>` and `From<Arc<Event>>` is accepted by the compiler only
  in the crate that owns `EventBuilder` and `EventBuilderExt`. `FavaPublications::publish` finalizes a builder
  first, with the scope's session key as the author unless the builder names one; the result is
  an unsigned `Event` that enters the queue's one existing path (A37), so there is no second
  signing door. `Fava::publish` resolves its session at `start()`, so `with_session` and a later
  log-in decide the author. A builder with no session fails with `PublishError::NoSigner`; one
  with no kind, or with content still to encrypt, with `PublishError::Build(BuildError)`
  (`MissingKind`, `Unencrypted`); publishing knows nothing else of encryption
  ([fava-event-builder](event-builder.md) A26). `fava-publications` depends on
  `fava-event-builder` for this. `FollowList::finalize(signer)` is deleted
  (`From<FollowList> for EventBuilder` replaces it). `fava-nip51`'s `List::finalize(signer)` is
  deleted too (2026-11-06): `List` converts into an `EventBuilder`, and a list with private edits
  fails with `Unencrypted` until `list.encrypt(&fava)` ([fava-nip51](nip51.md) A6, A7).
  `Fava::sign` stays: the user
  asked for signing on its own (2026-09-03, 2026-09-06).

- A44. **The in-memory publication store is an adapter crate (2026-11-06; built).** The user
  asked: "MemoryPublicationStore could just fuckign simply be an adapter in fava itself, instead of
  a fava-repl thing, like we havre for the event cache in-memory, this should be a
  publications-store/in-memory" ([EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)).
  `MemoryPublicationStore` lives in `crates/publications-store/memory` (package
  `fava-publications-store-memory`), beside `crates/publications-store/json` as
  `crates/event-store/memory` sits beside `crates/event-store/sqlite`. The old copy in
  `examples/crates/e2e-support` is deleted. Agent decision: the directory is `memory`, not
  `in-memory`, to match `crates/event-store/memory`.

- A42. **Serialized form (2026-10-28).** `PublicationId` serializes as its `Display` text, 32
  lowercase hex digits, and deserializes only that form. A derived `u128` serialization cannot
  go through `serde_json::Value` (`number out of range`), so `serde_json::to_value` failed on every
  publication type. `PublicationState` derives `Serialize` (`record`, and `signing_error` as its
  display text or `null`; it is not `Deserialize`, the error is not saved). The JSON store writes
  the same text, so its files hold `"id": "<hex>"`; a file with the old numeric id does not load,
  and no compatibility reader is kept.

- A33. **Terminal persistence reconciliation (2026-10-23).** `PublicationRecord::is_terminal()`
  exposes the complement of the existing unfinished-query predicate: stopped, or signed with
  routing finished and no unanswered targets. A refusal counts as an answer; acceptance is not
  required for terminality. fava-publications supplies
  every transition to `PublicationStore::save`. fava-publications-store-json removes the file
  on a terminal save, including when already absent, and writes nonterminal records as JSON.
  This implements A19's immediate-deletion policy without copying lifecycle rules into storage.
  In-memory terminal receipts remain readable for the current process.

- A36. **Silent loading and fixed event delivery (2026-10-21), initialization extended by A44.**
  `FavaPublications::open(store)` loads queryable records without emitting them. `on_event`
  attaches a callback shared by clones; `start_delivery` installs the existing signing/routing/
  relay dependencies and resumes unfinished work. Assembly first initializes the shared cache
  from unfinished records and their current intentions (A44). fava-events owns interpretation, including
  effects from publication records that arrive through the ordinary flow. This replaces A8a's
  restoration replay.

- A35. **Neutral query boundary (2026-10-20), removed 2026-10-23.** `FavaPublications::query(filters)`
  existed so fava-events could combine publications with the cache. The user decided that unfinished
  publications go into the event cache when published (the flow quoted in
  [fava-events](events.md), "The query is the cache's query"), which overturns the 2026-09-07
  ruling that an unpublished event does not belong in the cache. `publish` already emits the record
  into the ordinary flow (A34), so `FavaEvents::query` reads them from the cache and
  `FavaPublications::query` and fava-events' dependency on this crate are deleted
  ([fava-events](events.md) A48). Publication lifecycle remains private to fava-publications;
  delivery, durability and terminal-record eligibility are unchanged. A44 adds explicit startup
  initialization through the ordinary event input; restored unfinished publications no longer
  depend on a later delivery change to enter a memory cache. Stopping an unconfirmed publication out of
  the cache is [fava-events](events.md) A49: `stop` no longer re-emits the record; it calls the
  `FavaPublications::on_stop` callback with the event ID (a stop is not a record, so it has its own
  door), which the facade wires to `FavaEvents::stop_callback()`.

- A34. **Event-flow producer and read boundary (2026-10-17).** fava-publications emits its ordinary
  full record through the injected fava-events input on admission and later changes. The callback
  invocation remains synchronous; the target hands off processing to fava-events' own worker (fava-events
  A40) and does not wait for its cache reads or observation delivery.
  Its events are read from the cache (A35); fava-observations owns
  the resulting view. This replaces A8/A21's fava drain and source-only mechanisms. Durable
  publication intent and its relay answers remain separate from cache retention.

- A1. A publication's identity is a `PublicationId` that fava allocates (the time in nanoseconds
  plus a counter), distinct from the event id; the app supplies no id. It is allocated only after
  every check has passed, so no `PublishError` names an id.
- A2. A finalized input event keeps its author, ID and fields, whether signed or unsigned.
  An unsigned event is signed by its own author (A37).
- A3. The app finalizes the event once (`EventBuilder::finalize(pubkey)`), including its time and
  id. fava-publications does not independently calculate or check the id, normalize tags, or
  reconstruct the payload. Signing attaches the signature to that payload, so an event written
  offline keeps its authoring time and id.
- A4. Until it is signed, the retained event's signature is absent:
  `fava_primitives::Event.sig: Option<Signature>` holds `None` before signing. This is what the
  user's predecessor wish for a null, empty or "signature-pending" pending value (2026-08-12) and
  for "an empty sig field" (2026-09-15) describes, now realized directly in the retained type.
- A5. An input `Event` whose signature is absent (`sig: None`) is passed as a finalized unsigned
  event to the single signing operation. Any signed input goes straight to fava-events acceptance
  and is never signed again; its signature is not
  checked at admission; the source trust boundary is open in A8.
- A6. An unsigned `Event` admits whether or not its signer can answer yet (A37);
  fava-publications asks that signer for it and waits until it answers. A publication exposes no
  signing state of its own: waiting shows as an absent signature (`sig: None`); whether the signer
  can answer is the signer's own business ([fava-signer](signer.md) A2).
  An older ledger quote agrees that publishing through a read-only session fails immediately (an
  agent asked; the user agreed, 2026-09-07) — later, by date, than the offline-first material
  current code actually follows (the event "becomes immediately visible (as unsigned if the signer
  is not yet available ...)", 2026-09-03). Later still, the no-recheck ruling (2026-10-01, see A7)
  and the broader instruction to default to fewer checks ("err on the side of NOT checking things
  rather than on pre-emptive checking/validating things", 2026-10-10, named as applying to
  fava-publications) push the other way. That three-dated tension is open, not decided here; nothing new
  is invented to close it, and "read-only session" is not redefined beyond the ledger's own words.
- A7. fava-publications asks the signer for the fixed payload's signature and continues when it arrives;
  it does not compare returned payload fields or verify the signature again. A signing error is
  visible through `PublicationState::signing_error` (A39). The old returned-event comparison is
  replaced by the 2026-10-01 ruling. A signer
  returns only its signature string; fava-publications attaches it to the fixed payload
  ([fava-signer](signer.md) A6).
- A8. **Producer integration (2026-10-14), emission points narrowed by A38.** fava-publications
  emits its event with its accepted relays (`EventWithRelays`)
  to the assembly-provided sender on admission, signing and each new acceptance. fava's existing drain forwards that event
  to fava-events; fava-publications neither calls fava-events nor becomes a fava-events
  source in that assembly. Each initial edge still decides any checks before it supplies a record;
  no validation classification is needed.
- A8a. **Replaced by A36 (2026-10-21).** The earlier agent assumption emitted each stored full
  record through that same sender before delivery resumes. This restores fava-events' direct selection
  after fava reopens without making fava-publications a fava-events source.
- A9. A publication owns its destinations and each destination's factual relay result: `Accepted`
  or `Refused` with the relay's exact message. These factual
  per-intent results remain separate from the full-event relay observations it
  emits (A29). For each send, fava-publications supplies the record's `session` (A41) to the assembly's
  relay factory, so delivery uses the same account-specific relay runtime as other scoped work.
- A10. Destinations only grow. An exclusive publication's destinations are exactly its
  exclusive set, ignoring `on_relays`. Without exclusivity it starts from `on_relays` and adds every relay of each `Route` level it
  observes, keeping a relay that a later level omits. A destination is sent to as soon as the
  event is accepted and the destination is committed, even while routing is unfinished.
- A11. A destination's first factual relay answer settles it: the event is not sent to that relay
  again, and a later factual answer changes nothing (see Unsourced).
- A12. Each destination without a factual answer starts one `Relay::send` while the accepted,
  unstopped owner is live, keeping that relay wanted and connected. An explicit `OK false` records
  `Refused` and settles that destination. fava-relay exposes the count of actual connection attempts
  made while that send is retained; another intent's send of the same event has its own count.
  After another destination of the same intent has `Accepted`, a send that has made at least 20
  attempts is given up locally: the owner releases it, records the relay in
  `PublicationRecord::gave_up` (keeping `RelayAnswer` and `answers` strictly factual), excludes it
  from `unanswered_relays()` and intended-relay projections, reports `"gave up"` in
  `RelayDelivery::status()`, and stops retrying that destination across restarts. **Reconciled
  (2026-12-05):** the release still retains an open-connection `SendReply` so a late factual
  `Accepted` or `Refused` arriving on that connection records in `answers` and clears `gave_up`.
  Wakes, polls and router observations do not count. There is no deadline, invented refusal,
  intent-wide failure or relay retry policy here.
- A13. **Delivery ending, reconciled with A33/A39 (2026-12-05).** A stopped publication releases signing,
  routing and unsettled sends. Durable terminality (`PublicationRecord::is_terminal()`) is a stopped
  publication, or a signed event with `routing_finished` and `unanswered_relays()` empty (every
  target in `answers` or `gave_up`). A signing error ends the current attempt and is exposed
  separately by A39. Routing can discover targets while signing or sending; A10 supplies them
  as they arrive. Factual answers distinguish acceptance from refusal, while `gave_up` records local
  attempt exhaustion without fabricating a relay answer.
- A13a. **Separate requested published policy, not implemented by A39.**
  `PublicationState::published()` is the earlier proposed spelling for the app's "done". The app supplies one function,
  `Fn(&PublicationState) -> bool`, when it constructs `Fava` (`FavaBuilder::done_when`, passed to
  `FavaPublications::new`), for every publication, recovered ones included. The default,
  `default_done_when`, is public so an app can compose it: not while `routing()` (the routers are
  still looking), then the number of `Accepted` answers is at least the number of destinations
  capped to 2, and at least 1. So one found relay does not finish a routed publication before its
  routers finish; once they have, one relay accepting counts (2026-09-07 10:09 "100% of relays (in
  case only one relay was provided)"). The owner sets a private `published` field before every
  commit and for every state read back at startup; it is never written to the wire. There is no
  `Fava::published()`: `fava.publications()` and `fava.publication(id)` return the states.
  `is_terminal()` stays: "nothing more will happen" is a different fact from "done".
- A14. **Stopping, updated by A32/A35/A39.** `FavaPublications::stop(id)` records the stopped
  fact, then cancels unfinished signing, routing and sends. The event, destinations and answers
  stay; unsettled destinations stay unsettled, and factual late answers remain recordable.
  A39's live view reflects those retained facts. The scoped forwarding operation is
  `stop_publication(id)`.
- A15. **Live reads, replacing the earlier custom handle (A39).** Each returned
  `Live<PublicationState>` reads the latest state and independently awaits changes according
  to fava-live's normal contract. Dropping a view leaves publication delivery unchanged.
- A16. **Single-door publication enumeration (reconciled 2026-12-05).** `FavaPublications::publications()`
  and `Fava::publications()` return `Vec<Live<PublicationState>>` (projected in Swift as
  `[LivePublication]`) containing every currently retained publication — both restored unfinished
  intents and in-session publications — ordered by `PublicationId`. There is no separate pending
  list, `PublicationsSnapshot` wrapper, `for_event` lookup, or cursor pagination. The event input
  (`Publishable`) carries only the event; relays and account come from the scope ([fava-scope](scope.md)).
- A17. **Store errors only at `open` and `publish` (reconciled 2026-12-20).** A publish needs relay
  work enabled and either a non-empty work relay set or routers permitted and able to route
  (installed with at least one router, or not yet installed). Otherwise it returns
  `PublishError::NoDeliveryPath` before anything is retained.
  Admission saves the newly admitted publication record; if the store fails that write, `publish`
  returns `PublishError::Store(StoreFailure)` and retains nothing. That (plus startup `open`) is
  the only place a store failure reaches a caller: post-admission transitions (`stop`, `answer`,
  `Fava::stop_publication`, and internal delivery updates) return `()`, updating memory and
  notifying observers whatever the store's result, and logging nothing: a failed write is lost if
  the process restarts. There is no owner-failure state. The user said a persistence error may
  simply lose the data and that the failure-state machinery needs "Complete deletion" (predecessor,
  2026-08-18 20:29).
- A18. **Publication store boundary and crash-safe JSON persistence (reconciled 2026-12-05).**
  fava-publications owns the publication facts and transitions; the app-provided store owns
  encoding, storage and terminal-record retention. The initial adapter is
  `fava-publications-store-json`, storing each publication at an app-provided directory's
  `<publication-id>.json`, as requested on 2026-10-07. Each non-terminal save writes to a unique
  sibling temporary file (`<id>.json.<pid>.<seq>.tmp`) and atomically replaces `<id>.json` via
  `fs::rename`, cleaning up the temp file on failure. `load()` returns an empty vector for a
  missing directory, propagates directory-level I/O errors, ignores non-`.json` files (including
  leftover `.tmp` files), and skips individual corrupt or unreadable `.json` files so one damaged
  file cannot abort startup. Core fava-publications contains no filesystem implementation or JSON
  codec. No old layout is migrated or tested for refusal ([Verification](verification.md) A16,
  [Product](product.md) A9). The synchronous `PublicationStore` boundary loads records with
  `load()` and saves the one publication that changed with `save(PublicationRecord)`, including its
  terminal state. The canonical `PublicationRecord` carries the event, routing state, destinations,
  factual relay answers, and `gave_up` relays.
- A19. fava-publications reports terminal transitions to the adapter; it does not choose an on-disk
  retention algorithm or filter a durable queue itself. Only unfinished work resumes. Terminal
  results remain in memory for the running process (A14, A21), and `published()` is not the
  persistence cutoff. The user offered
  immediate deletion or periodic GC of terminal files. Immediate
  deletion is the chosen initial JSON-adapter policy because it needs no timer (including when
  20-attempt give-up makes `is_terminal()` true, A12/A13); this is an agent
  implementation decision within the alternatives the user authorized.
  `fava-publications-store-memory` intentionally retains terminal records in memory per its
  documented test/REPL contract. If an adapter retains terminal records, they must not resurrect
  unfinished work on restart.
- A20. On restart, `FavaPublications::new` loads the saved event and publication progress and resumes
  missing work. A missing signature is requested from the author's signer (A40); unfinished routing is requested
  again while keeping recorded destinations; events are sent again to unsettled destinations.
  The 2026-10-10 ruling removes a separate admission-proof/restoration classification: neither the
  builder's id nor our own signer's signature is rechecked to restore observation. The replacement
  observation interface remains unapproved; no signing request itself is persisted.
- A21. **Replaced source mechanism.** The earlier mechanism made fava-publications an event source
  for reads. Under A8 and A36, admission and record changes hand the
  full retained record to fava-events through fava's one drain. fava-events retains all of those events and
  their causal facts, and is the sole owner of usefulness selection. An exclusive read admits a
  record only with matching retained destination intent or actual relay provenance
  ([fava-scope](scope.md) A6, the 2026-09-30 correction). fava-publications does not depend on the event
  cache keeping an event (see Unsourced).
- A22. **Superseded (2026-10-27 / 2026-11-09 / 2026-12-05).** Event/pubkey tagging, `reply`, and
  `repost` do not live in `fava-publications`; all of them live on `EventBuilder` in
  `fava-event-builder` ([event-builder](event-builder.md) A8, A13–A15, A27;
  [boundaries](boundaries.md) A8), and group `h` preparation lives in `fava-simple-groups`
  ([protocols](protocols.md) A13–A15). `fava-publications` accepts `Publishable` drafts/events and
  does not construct protocol events.
- A23. For a routed publication, fava-publications passes its existing event information through
  [fava-routing](routing.md)'s publication request as a fixed snapshot when the route opens, before
  signing if needed, and reads back relay URLs only. Signing does not update that snapshot or
  reopen the route. There is no second
  publication-specific description copying that event, and no stored publication author distinct
  from the event's author. It stores nothing about which router chose a relay or why. The exact
  routing request type is a design choice; the 2026-10-01 ruling calls for removing duplication,
  not a new routing feature.
- A24. An edit of a replaceable event is a complete builder made from the best version known at
  the time (for example `fava_follows::FollowList`) and published like any event; a newer version
  found later is not merged into it. Merging concurrent edits is out of scope.
- A25. Publishing an event again, including an already signed event of any author, is a new
  publication with a new id and its own sends. There is no retry call on a publication.
- A26. Each completion advances the publication it belongs to: signing completion advances its
  acceptance; acceptance starts its sends; a route update adds its destinations; an answer updates
  that destination. Startup enumerates unfinished publications once to resume them. There is no
  history-wide progress scan on every change, generic scheduler, or app-facing progress-driving
  operation. The old public `advance_signing()` and `advance_event_acceptance()` design is
  replaced by the 2026-10-01 answer.
- A27. `FavaPublications::new` takes the relay pool and the shared routing engine and resumes recovered
  publications there: their waiting sends start and their routes open. There is no install step and
  no state without a pool or routing engine. It also takes the app's `done_when` (A13a).
  `Fava::new` passes all three, after it installed its routers ([fava](fava.md) A49;
  `Fava::builder` no longer exists).
- A29. **Replaced by A38.** A publication's relay update carried the full event, the relay and an
  optional observation time, with no time meaning an intended destination. Now only an accepting
  relay is sent, with the full event; intended relays stay in `targets`. There is no redundant
  intended bool and no id-only update: the cache needs the event when that relay first arrives.
- A30. **Producer implementation decision (2026-10-14).** fava-publications retains the ordinary
  event with the publishing account and destinations that directed each intent (A38, A41). It emits the event with its accepted relays through the ordinary event input;
  signing and relay delivery remain independent producers and do not call a concrete fava-events instance.
- A31. **Producer execution decision (2026-10-14).** Opening fava-publications with its assembled
  signing, routing and relay producers resumes saved intents immediately. The saved targets are the
  explicit targets and routing adds targets as it resolves; observed relays are never made
  into targets. A completed signature replaces the retained event, and an accepted relay answer
  adds that relay to the relays emitted with the event.
- A32. **Producer runtime decision (2026-10-14).** fava-routing opens from the retained ordinary event
  before signing completes and saves each target as it is found. Stopping an intent cancels its unfinished signing, route and send work without clearing
  its record or refusing a later factual relay answer. Stopping and giving up a destination retain
  the event, intended destinations and independent relay provenance.

## Design

### Publishing

An app publishes an event builder, or an event as it is, through `Fava::publish(..)` and its
builder ([fava-scope](scope.md) A28, A43). `FavaPublications::publish` receives it and the
resolved scope, checks its delivery path, finalizes a builder with the session's key (A43), checks
the signer of an unsigned event (A37) and the initial store save (A17), then returns a
`PublicationId`. Delivery proceeds as signing, routing and connections permit. The facade's
`publication(id)` read forwards the owner's live progress view (A39).

```rust,ignore
let id = fava.publish(EventBuilder::new().kind(1).set_content("hello")).start()?;
let copy = fava.publish(seen_event).only_on_relays([archive]).start()?; // as it is
let mut progress = fava.publication(id).expect("admitted publication");
let state = progress.snapshot();
println!("{:?}", state.record.answers);
progress.changed().await?;
println!("{:?}", progress.snapshot().record.answers);
```

### One publication

`PublicationState` exposes its `record` and runtime `signing_error` (A39). The record supplies
the event, intended destinations, factual answers, `routing_finished` and `stopped`.
`unanswered_relays()` identifies pending targets, and `is_terminal()` reports A33's existing
durable terminality. The event exists from admission; its signature is absent until signed.
The same state reports a signing failure without changing the persisted record. A retained
view reads the latest state and awaits changes; cancellation remains `stop(id)`, forwarded
by the scoped API as `stop_publication(id)`.

### Signing and acceptance

For an unsigned event, fava-publications asks the author's signer to sign it and keeps waiting while that signer cannot answer (A6, A37); with no signer for the author it records `SignerUnavailable` (A40). Once signing settles (either producing a signature or returning a signer refusal), fava-publications updates the publication and drops the signer immediately before relay delivery completes (A37). The returned signature
completes that same event (A7). The
retained full record is updated in fava-publications; relay delivery and any fava-events composition consume
that producer independently. An event already signed at admission skips signing and retains no signer (A5, A37). Each
completion advances its own publication (A26).

### Visibility

A publication's event enters the ordinary flow through fava-events' quick handoff, unsigned or
signed; its callback return does not promise that a live view consumed it. Once processed it is
in the cache and visible to queries (A34–A35). fava-events processes the input on its worker.
An exclusive read
also admits a current intended destination through the shared cache's temporary association
(A44, scope A6). The event level and how reads combine it with stored events are
[fava-observations](observations.md)'.

### Destinations and answers

With exclusivity, destinations are exactly the exclusive set. Otherwise fava-publications asks the
shared `FavaRouting` for a `Route` and adds each relay the route names, keeping any relay it has taken
(A10, A23). It passes its retained event as the fixed route-opening snapshot, including while
unsigned; `author()` reads `event.pubkey`. The acting account does not replace a supplied event's
author. fava-publications knows neither how many routers there are nor which chose a relay. When
the route reports `finished()`, the set closes and the route is dropped (A13).

fava-routing completion closes the destination set; it does not start delivery. Each destination is
sent to as soon as it is committed and the event is accepted, including while routing remains
unfinished.

For each destination without a settled result, fava-publications holds `relays.relay(url, record.session).send(event, record.session)`, which
keeps the relay connected, writes the event again after a lost connection, handles AUTH through
the app's policy, and completes with the relay's `OK` as `SendOutcome::Accepted { message }` or
`SendOutcome::Refused { message }` ([fava-relay and fava-relay-pools](relays.md), [Authentication](authentication.md)). An intended
destination stays in `targets` and participates in the cache's current intention set while
unanswered and unstopped (A44); acceptance sends the full event with that confirmed relay (A38). The first relay
answer is recorded with its exact message and settles that destination (A11). A destination with
no relay answer is given up locally only when another destination accepted the intent and its active
send has made 20 real connection attempts (A12). Give-up records that relay in `gave_up` (settling
it for `unanswered_relays()`, `is_terminal()`, and intended-relay projections and displaying
`"gave up"` in `RelayDelivery::status()`) without fabricating a factual `RelayAnswer`; a late
factual answer arriving on the open connection still records in `answers` and clears `gave_up`.

### Stop and await progress

`stop(id)` ends the publication's remaining work and keeps its receipt (A14); `stop`, `answer`, and
`stop_publication` return `()` (A17). `publication(id)` returns one live state and `publications()`
lists every retained publication (A15, A16); callers read `snapshot()` and await `changed()`.
Retained results stay inspectable in memory, including after stopping. The JSON adapter removes
durably terminal records (A19/A33).

Dropping the last `FavaPublications` (or `Fava`) handle cancels all in-flight delivery tasks and
releases their `Route`, `SendHandle`, `SendReply`, and signing handles without marking persisted
publications stopped, calling `PublicationStore::save()`, deleting durable files, or firing
callbacks, so reopening resumes unfinished publications normally (A45).

### Storage and restart

fava-publications owns the current state and tells the app-provided adapter when it changes (A18,
A19). The adapter owns its encoding, files and retention. The initial JSON adapter uses one file
per publication in the directory the app supplies; it is separate from `fava-publications`.
`PublicationStore::save` receives one canonical record, including terminal transitions; the JSON
adapter deletes terminal files (A18, A19). Restart restores the event and progress needed to resume signing, acceptance, routing
and unsettled sends (A20), rather than reconstructing intent from a status label. A store
failure fails admission or loses a later write without stopping in-memory progress (A17).
Assembly initializes unfinished loaded events and their current intended associations through
the existing event worker before routers and delivery start (A44); pending associations
themselves are not persisted in the event backend.

### Building events

Apps and protocol crates build ordinary `fava_event_builder::EventBuilder` values, setting any kind, tags,
content and `created_at`. Tagging events and pubkeys and `reply` are methods of `EventBuilder` in
`fava-event-builder` ([event-builder](event-builder.md) A8). `repost` from a `RepostTarget` is
open (A22). A replaceable-event edit is an ordinary builder from the
best version known (A24). Protocol crates return builders and a `Scope`, and the app publishes
them ([Protocols](protocols.md), [fava-scope](scope.md)).

### Crates

Among fava crates, `fava-publications` owns durable intents over `fava-event-model` and
`fava-scope`. Relay delivery, accounts, routing and fava-events consume the owner without becoming a
concrete dependency of it.
