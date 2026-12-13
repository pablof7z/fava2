# Boundaries

Who owns what in fava2, and the rules that keep each crate to its own job. One rule cuts across
every area: [Product](product.md) has the product rules; each owner's behavior is in its own spec
([fava-live](live-values.md), [fava-signer](signer.md), [Authentication](authentication.md),
[fava-relay and fava-relay-pools](relays.md), [fava-event-store](event-store.md), [fava-events](events.md),
[fava-subscriptions](subscriptions.md), [fava-publications](publications.md), [fava-routing](routing.md),
[fava-scope](scope.md), [fava](fava.md), [Protocols](protocols.md)). How the boundaries are proved is in
[E2E apps](e2e-apps.md) and [Verification](verification.md); how agents work with the user is in
[Miscellaneous](misc.md).

## Requested

The user has stated the boundary rules many times, in NMP and the first Fava before fava2. fava2
replaces both, so the rules are quoted here as directions for this product. Statements that are
about NMP code fava2 does not have (Chirp, Swift, the kernel) say so, and say how the rule carries.
Where a theme holds a rule the user repeated, the clearest statements are quoted and the count is
in the prose after them; counts are of the messages found, so they are lower bounds. The ledger's
statements on ownership are in `docs/EXPLICIT_REQUIREMENTS.md` under Product, fava and Protocols.

### One owner per fact

> so whats the source of truth of what relays to use on rust and what feeds into it?

2026-05-20 13:42, Codex session `019e44e4-ddd4-7aa3-9c70-5606309ddb6b`. Asked for the source of truth for relays; repeated verbatim four more times that day (13:46, 14:02, 14:27, 18:21) while the agent had not answered.

> Anything that introduces a cash or any source of truth from something that should typically be derived from the events cash it's probably a smell. Create a issue to make sure to run an audit on NMP code base to make sure that we don't have any violations like contact cash or np..com

2026-07-01 07:26, Codex session `019f1a55-a5e5-7d92-ad9b-34059f4c813b`. The user said a cache or second source of truth for event-derived data is a smell.

> the reason why I think reading from the outbox via a separate thing creates a second path of what should already be being served through one path; livequery must already serve stuff from the pending items, otherwise if I publish something we need to fake the optimistic publishing synthethically, but if the "pending publications" behaves exactly like a relay it's just another entity (like a relay) that sends us an event.
>
> I might be persuaded that my thinking here is not correct, so feel free to push back, it's more of an instinct that I have

2026-07-26 23:35, Claude Code session `d736eb69-e133-4baa-a046-666d7e0bb2ec`. The user explained why a separate outbox read path is a second path.

> whatever the fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST -- THAT'S IT

2026-08-17 15:15, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user said verification happens only at ingest.

> … "t does mean EVENTS has two writers in two crates (publish and the canonical row path) rather than two writers in two modules. That is a reason to route publish's EVENTS mutation through the resolver door, not a reason to keep the crate merged." => this sounds bad. what's the "canonical row path"? this sounds like something to fix

2026-08-18 19:09, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. The user rejected two writers of one table in two crates.

> … yes, on not carrying two sources of truth for one fact. …

2026-08-30 18:12, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. The user confirmed one source of truth per fact when folding a design review.

A cache, a second read path or a second copy of a rule is the smell each time: the fact has one
owner, and everything else asks it or reacts to it. Signature checking is the same rule: once, at
ingest; a second check in another layer is a second owner.

> From the point of view of fava-events, all events are "trusted"; fava-events makes no judgement
> on whether an event is trusted or not -- "trust" is something that the thing that brings an event
> into the system to assess whether it's trusted, the moment is sent into fava-events that means
> that the event is already "trusted". Validating and checking things about an event happens ONLY at
> the edges, NOT throughout the entire fucking system again and again and fucking again!!!

2026-10-10, current conversation. This changes the earlier description of a shared fava-events ingest
check: the input edge owns whatever checks it needs before the event enters the rest of fava2.
`fava-events` receives an ordinary admitted event and makes neither a trust nor validation judgment.
Superseded on 2026-10-26: the user placed the id and signature check in `fava-events`
([fava-events](events.md) A52).
The user named a relay receiver only as an example, not as a settled placement; observers do not
validate events.

### A layer must not do another layer's job

The user's own word for the violation is "SRP", used at least 14 times between 2026-06-18 and
2026-09-01, next to "separation of concerns", "leaking concerns" and "boundary". Some plain
statements first:

> review all of these github issues -- let's make sure we are properly observing proper SRP and not coupling modules out of laziness -- remember: proper architecture ALWAYS

2026-06-18 21:45, Codex session `019edc92-b628-7ce1-be8a-c3d1013f2969`. Reviewing the hl issues.

> isn't that a concern of the UI? and more broadly, isn't that a concern that is shared by everything and not scoped only to relation counts? for example, if we're showing a list of items in a feed that has 500 items we are supposed to (per nmp-feed?) to already virtualize the list so we don't attempt to show 500 items, with loading of kind:0 of all the authors in the list, etc and instead we only show the stuff that is or might soon be within the screen? This visible-note-relations-action seems like a too-tightly-scoped primitive that must (and already is?) generalized further
>
> please defend your thesis, to me this seems like a SRP violation

2026-06-30 07:10, Codex session `019f174d-3648-7021-a77d-615bdcb61071`. The user asked whether visibility handling is a UI concern and called a narrow primitive an SRP violation.

> and even broader; let's send a bunch (5? 10? 20?) subagents to review all corners of nmp to ensure that we are sticking to proper engineering, proper SRP, DRY, that we understand properly and respect the responsibiltiies of the different modules and avoid leaking concerns and gluing together module that shouldn't be.
>
> (even if something was "accepted" because someone wrote a document saying that it was ok to make a hack; that's not "accepted")

2026-07-26 01:22, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`. The user asked for a broad architecture review.

> what I'm saying is that these massive things are doing a million responsibilities, mutating state all over the place, massively coupled, with all imperative programming everywhere, and breaking these into clearly defined interfaces with clear boundaries will highlight horrible unnecessary coupling, state ownership and all shit like that; it's not a matter of removing dependencies, it's a matter of clearly stating what owns state, what mutates it, where pure functions can live, and all shit like that

2026-08-16 12:25, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. The user stated the purpose of splitting: ownership of state and mutation.

> the whole point of composition is that these higher level crates compose on the primitives and are SIMPLE! they dont need to reinvent the fucking wheel!!! if an even comes to them that's fucking it, it should be decoded, we are not going to check in this crate "is this signature fucking valid?", oh what's the hash of the event, oh no! it doesnt match what I expected! Oh no! it has 6 tags, oh my god, the humanity! we can't have more tha 4 tags!!!! …

2026-08-24 13:37, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Reacting to a simple-groups proposal that checked signatures, hashes and tag counts inside the protocol crate.

> ANYTHING THAT IS NOT WITHIN THE CONCERN OF FUCKING NIP29 IS OUT OF THE FUCKING CONCERN OF THIS FUCKING CRATE ARE YOU FUCKING INSANE?!?!? HOW IS THAT NOT FUCKING OBVIOUS!??!?!??!?!?!!

2026-08-24 13:38, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Same reaction, next message.

> > Public family decoders may accept ordinary Event/EventValue primitives and decode only NIP-29 meaning; they do not verify trust, ids, signatures, or generic bounds.
>
> This is SO fucking obvious, you better fucking generalize the fuck out of this to ANY other crate; yes, I want fucking SRP and composition and proper fucking software engineering, not fucking every single crate reinventing electricity, atoms, the sun. Each fucking crate should concern itself with what it fucking does, not with the rotation of the axis of the fucking earth!!!

2026-08-24 13:40, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Quoting an agent's line on NIP-29 decoders and asking for it to hold for every crate.

#### The app and the library

> but I don't get it, are you suggesting we bake app-specific domain logic into NMP itself??? Yes, swift shouldn't own business logic, but nmp shouldn't have any business logic on how "agent approval" (soemthing that is completely within the scope of a particular app) should work

2026-05-17 20:49, Codex session `019e37a2-d4e8-7453-9542-b1f97f0a7173`. Reacted to an agent proposing NMP bake in app-specific agent-approval logic. NMP. The rule has a second half that carries unchanged: the library holds no logic that is one app's own.

> I said like six billion fucking times that chirp ONLY USES the marmot shit, but its fucking supposed to be part of fucking NMP!!!!

2026-05-19 12:36, Claude Code session `fe79b2c4-3f04-4fc9-8dde-08f19a3190b4`. Reacting after the agent kept placing Marmot in Chirp; stated as said many times before. NMP: Chirp was the showcase app and the Marmot (MLS) code the agents kept putting in it was the library's. fava2 has no app in the library; the rule carries as: an example app (`examples/fava-repl/`, e2e-apps A87) holds no logic the library should provide.

> you seem to be writing very low-level code to make chirp work... the whole point of chirp is to prove things can be done simple because NMP takes care of all the complex logic... -- you need to identify where that very complex logic belongs or come up with a very sound explanation why it belongs to app-level.
>
> to me, right now, what you are doing is as if an operating system expected to implement a printer's printing protocol because it wants to be able to print images or if it had to understand how an SSD is to be used because it wants to write a file

2026-05-26 10:30, Codex session `019e6343-0242-78a3-9d2c-3be94630ecf0`. The user reacted to an agent writing low-level protocol code inside the chirp showcase app. NMP, of Chirp. Carries: an app says what it wants and the library does the protocol work.

> chirpt tui shouldn't know about lnurl... an app should just say "zap this event with this amount and with this message" -- that's it... whart happens when we support other zapping protocolos like NIP-61? scope concerns appropriately! an app shouldn't need to know about this stuff!

2026-05-26 10:32, Claude Code session `95156e27-58fe-4e26-9530-1778033c4559`. The user reacted to chirp-tui knowing about lnurl for zaps. NMP, of a TUI app. Carries: an app does not learn a protocol's mechanism (here LNURL for zaps).

In fava2 the measure of the app-side rule is the e2e apps: see [Product](product.md) and
[E2E apps](e2e-apps.md).

#### A protocol crate does only its protocol

> why would nip29 require anything special about nip-22? kind 1111 is just yet another kind, like any other kind, inside a nip-29 context -- it doesnt require anything that any other kind withing a nip29 context doesn't require (i.e. an h tag and writing to the group relay(s))

2026-05-23 20:56, Claude Code session `1670fcb8-f275-498c-975b-8bd912331ded`. Reacted to NIP-29 code special-casing kind 1111.

> no, that's wrong! nmp-nip29 exposes a "publish this event" the architecture should be
>
> use nmp to generate the base event, in pseudocode it would be:
>
> const event = nmp_reply_to_event(base_event) // generates whatever reply shape it needs (might be nip-22, might not be nip-22, that's up to nmp)
> event.content = "ok, fine";
> nmp_nip29.publish_event(event) // nip29 crate adds the h tag, signs, publishes to the right event, also might add the "prev" tags, etc.
>
> Use an opus agent to help you design this

2026-06-28 08:04, Claude Code session `d9be7578-af06-4047-a00f-92ab4fa1189d`. Correcting the reply/publish split: nmp generates the event, nip29 publishes it.

> that's fucking retarded! NO! nmp.nip29 MUST have a SINGLE function to publish ANY event! it doesn't know ANYTHING about how other kinds' replies are published, it doesn't know ANYTHING about concerns of other crates -- all nip29 crate understands is concerns of nip29 -- group creation, group mgmt, group discovery, and all group* things, it doesn't know "generate a reaction to event x" or "publish a reply to event y"
>
> Do you fucking udnerstand?!
>
> registerGroupChat should not register to any fucking kinds! I said this so many times already! nip29 doesn't understand ANY kind other than the nip29 kinds (3000[1,2,3], 90xx, etc)

2026-06-28 08:14, Claude Code session `d9be7578-af06-4047-a00f-92ab4fa1189d`. Rejecting an agent's design where nip29 registers for other kinds' replies.

> … three separate things: event construction, event signing, event publishing
>
> for example, an app might say "the user wants to reply to event x"
>
> this is pseudo code, don't use this API nor this names:
>
> reply_event = reply_to_event(event)
> reply_event.content = 'nice!'
> publish_event(reply_event) // where to publish, signing, etc, taken care of by NMP
>
> // all the same, but publishing as some other signer
> publish_event_as(reply_event, some_non_primary_signer_object)
>
> react_event = react_to_event(event, '+')
> publish_event(react_event) … // or publishing an article in a nip29 group
> article = new_article()
> article.content = 'this is my article'
> article.title = 'Hello World'
> nip29.publish_event_to_group(article, 'group-id') // it adds the 'h' tag, it publishes to the appropriate nip29 relay
>
> // or replying to a nip29 event
> reply_event = reply_to_event(event)
> reply_event.content = 'nice!'
> nip29.publish_event_to_group(reply) // maybe it gets the h tag and relay from the event id we're replying to? or the app maybe just passess it if that's simpler …

2026-06-28 11:13, Codex session `019f0dc3-5b56-79d1-a14b-5746c93e5879`. Explaining construction, signing and publishing as three separate things.

> nip29 doesn't own kind 9/11!!!! … I want to be able to run some fucking command in the NMP codebase or any nmp-app's codebase and be able to get a completely compile-true version of "what does each crate own"?
>
> i.e. I would like to be able ot run ... whatever `cargo run .... | grep kind:9 | grep nmp-nip29 | wc -l` and validate that it properly comes back with 0. Or `nmp crate-ownership` and read exactly what nmp-planner does, what kinds it understands and be able to verify no other crate is trying to replicate its responsibilities. … I think ALL crates MUST define this, not just some of them, and they should also define a one-or-two-liner describing what the crate is.

2026-06-30 08:16, Codex session `019f1771-3da5-7d63-9dec-133bf4f1759a`. The user set the rule that nip29 does not own kind 9/11 and asked for a compile-true report of what each crate owns.

> let's make a new crate for nmp-replies which is in charge of deciding whether we use nip-10 tags and kind:1 or nip-22 stuff -- should be used for both reads and writes (i.e. it should provide a builder that apps can use to say "I want to reply to this base thing" (i.e. nip-22 allows replies to non-event things like url's or podcasts or geo locations, etc) -- this should be the right (only?) way apps can reply to something
>
> implement the whole thing, validate it, PR it

2026-06-30 08:23, Codex session `019f177c-e16c-7f13-9deb-a9206ab23bcb`. The user asked for one crate that owns choosing NIP-10 versus NIP-22 replies, for reads and writes, as the only way apps reply.

> … 2. yes, that's right -- in legacy NMP we had this concept of a crate "owning" specifically and explicitly kinds or intents or something like that (send a sonnet agent to research before you do any other delegation) which was useful as a way to understand/prevent scope drift (nip29 coding anything specifically that doesn't involve the nip29 kinds; there was a tendency to write kinds like kind:9, kind:11, kind:30023 within nip29 which are completely outside the boundries -- this happened many times in different situations) …

2026-07-11 07:32, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`. The user said crates must own their kinds explicitly because nip29 repeatedly coded kinds 9, 11 and 30023.

> to be even more clear:
>
> the app should be able to say "publish this event" and it would default to using outbox. "publish this dm" and it would use nip17 routing, without the app having to say which are the nip17 relays that should be used -> the nip17 crate provides the relays that need to be used for communication between two pubkeys. "publish this wiki" and nmp-wiki would provide an overridable relay that respects the underlying user's wishes. "publish this kind:1 to this nip29 group" and the nmp-nip29 crate would route to which group (h tag and relays) it belongs to. Or the app might say "publish this event to this exact relay I'm giving you". It just might be, for example, that the user sees a cool event from someone they follow and they right click in their app and decide to publish that exact signed event, as-is (i.e. signed by the user they follow) to their own personal archive relay.

2026-07-28 20:23, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. The user clarified that routing belongs to per-NIP crates, not to the app or to NMP core.

> the more I think about it the more I think that dropping a bunch of nip-related things that happen to be lists into nmp-nip51 crate is not the right way.
>
> For example, if I want to view/edit the 10009 kind, the nmp-nip29 crate should be sufficient; just because the kind is defined in nip51 doesn't mean that the conceptual concern is bounded to the nip51 crate -- thoughts?

2026-08-12 08:45, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. The user said the NIP-29 crate should handle kind 10009 although NIP-51 defines it.

> ok, this is exactly why I asked you for the nip51 examples. ALL of those are WRONG. NONE of those belong in nip51. NIP-51, as it stands, is a dumping ground of completely unrealted concepts (mute list, followsets, bookmarks, pinned events) and all they have in common is that the semantics are the same.
>
> ALL those examples should be independent crates, whenever we want to support them, that provide that functionality like nmp-bookmarks, nmp-followset, nmp-mutes, etc, etc

2026-08-12 10:20, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. The user rejected NIP-51 examples in the agent's proposal.

> dude, seriously, please stop say "zero app callers" -- yes, of course there are zero app callers of things we are fucking designing right now! apps DO need to say "sign with this fucking signer"!!!! jesus christ!
>
> capabilities (if by that you mean nip29, nip02) shouldn't be determining the author themselves, that's not DRY, nor SRP, it should be the underlying mechanism (event builder I guess?) that does that; not redoing the same fucking code in a million places. like on swift it could be nmp.follow(bob, as: alice) or nmp.follow(bob) (follow with the current account) …

2026-08-17 21:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user said capabilities must not determine the author themselves; one builder mechanism does. The rest of that message, about an agent's Coverage/Supplemental note, is left out.

> "Reacting inside a NIP-29 group breaks." => THAT'S TRUE -> WE NEED THESE EVENTS TO ALSO PROVIDE A NON-BATTERIES-INCLUDED-WE-WILL-PUBLISH-FOR-YOU. The publish function should be just a nice wrapper on the primitive that only constructs the event and returns it.

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user said protocol events need a construct-only primitive and publish is a thin wrapper on it.

> "Kind 10009 belongs to NIP-51, not this crate"
>
> NO! bullshit! there MUST NOT BE A NIP-51 CRATE

2026-08-24 13:43, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Reacting to an agent moving kind 10009 out of the simple-groups crate because NIP-51 defines it.

> "NIP document numbering does not define crate boundaries." => fucking tattoo this shit on the fucking agents.md

2026-08-24 13:45, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Reacting to "NIP document numbering does not define crate boundaries."

> to be clear, even without fava-standard or anything like that, fava-simple-groups should be the only one in control of saying "10009 edits? I got them" -- is that what you're saying or are you just saying "move the coupling from fava-builtin-codecs to fava-standard"?

2026-08-29 18:42, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. The user asked whether simple-groups alone should own claiming kind 10009 edits.

The same finding came back in every era: NIP-29 code naming other protocols' kinds, reactions
inside a NIP-01 crate, list kinds in a NIP-51 crate, simple-groups validating signatures, ids, tag
counts and query limits.

#### The entry point and the core know no protocol

> wait, why are you introdiucing kinds again in the core code? we explicitly had removed subscribing to kinds 1, 6 since that hardcodes a kind:1 client but this is for any type of client -- what the fuck are you doing?

2026-05-28 09:01, Codex session `019e6da2-c948-77e2-ae69-d684f04b82e5`. The user reacted to kind-specific subscriptions reappearing in core code.

> the concept of timeline item existing in the nmp core sounds completely incorrect - "timeline" is a concept that should live in a higher level... not the kernel... don'g we have an nmp-feed for this kind of thing?

2026-06-03 11:08, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`. The user objected to a timeline item concept living in the kernel.

> oh, no, you'r saying that nmp would need to depend on ALL crates that provide this replaceable event functionality??? nah, that's not gonna fly -- obviosuly! that's the opposite of the design we want!

2026-08-13 06:24, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. The user rejected a design where nmp depends on every replaceable-event crate.

> so "fava" learns what "follow" means? like the fava crate will be coupled to nip02 crate?

2026-08-29 17:47, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. The user asked whether the generic fava crate would learn NIP-02 follow semantics after an agent's materializer redesign.

> … well this is obviously stupid and makes fava aware of fucking simple groups... fava shouldn't know simple groups crate exists or shit like that

2026-08-29 19:06, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. The user reacted to an agent proposal where fava lists `fava_nip02`, `fava_bookmarks` and `fava_simple_groups` materializers.

#### Transport, relay, authentication and publishing layer with each other

> … nmp-publish should become its own crate.
>
> author_route_needs or anything like it should not be part of it -- that's routing concern, publish is not concerned with how to route. …

2026-08-18 19:02, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Answering publish-queue design questions.

> for NDK I had to break responsibilities of relay's networking and relay's query execution into very distinct modules -- I would expect the same to hold here: how to aggregate subscriptions at the relay level, how to execute them, state of active subscriptions, etc, is a very different concern to networking with the relay

2026-08-19 09:22, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. During the NMP cut-list review.

> I think there's a violation in it where frame decoding is happening in different crates, a crate provides the function to decode a frame, but shouldn't frames be decoded in a single place and then something happens so the frame that comes in goes to whatever needs that particular message from the relay in already encoded form? like why is fava-observe and other crates that have other responsibilities decoding their own frames?

2026-08-31 11:01, Pi session `01a05778-1709-757a-8615-ff510ce0c0d4`. The user stated the frame-decoding boundary violation in Pi.

> I just literally don't understand why observe has to know fucking anything about auth? why is it in passing things around for some authentication? I don't get it -- /hash-out /high-level

2026-08-31 11:49, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. The user objected to fava-observe carrying authentication. Repeated at 2026-08-31 12:05.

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
> otherwise we're leaking envelope construction everywhere …

2026-08-31 13:45, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The user objected to publisher and observe crates building `["EVENT",...]` and `["REQ",...]` frames themselves.

> Authentication denied is not a valid state of relay delivery outcome (which could just be called PublishingResult); authenticationdenied is about authentication status, not publishing …

2026-09-01 13:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The user objected to auth status leaking into the publish outcome enum.

> why is all this garbage so stupidly complicated!!! this is all insanely yagni!!!
>
> the authenticator shouldnt connect to any fucking relay!!! …

2026-09-01 14:58, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The user repeated the ruling that the authenticator uses the existing connection.

> "stop fava-auth exposing state/authenticated at all. Nothing outside it needs a second opinion about a connection." => yes, I agree; observe/publish shouldn't need to know anything about authentication, they just need to know i they tried to do something and it was stopped/limited by authentication, in which case they might listen for an authentication change in the relay status to retry in the same way that observe/publish need to know when a relay they wanted to req/publish to entered CONNECTED state. …

2026-09-01 22:07, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The user agreed observe and publish stay ignorant of auth and react only to connection state.

Other areas hold the behavior these settle: frame decoding in [fava-relay and fava-relay-pools](relays.md), the
authenticator using the existing connection in [Authentication](authentication.md).

#### Presentation

> NO event should trigger a kernel requesting the kind:0 of the author... EVER! That is ALWAYS the concern of the presentation layer to say "I need to render a kind:0 of a user"

2026-05-30 08:19, Claude Code session `6a951af3-7b08-4d8d-adfd-361609270d50`. The user ruled that events never trigger kernel kind:0 requests; the presentation layer asks. NMP, of a display layer. fava2 has no display layer; the rule carries as: the library returns full pubkeys, ids and data, and the app decides how to show them.

> that's not quite formatting; that's unit/type conversion -- it does belong in a reusable piece of code -- not reimplemented a bunch of times.
>
> there's a difference between providing a function that converts a timestamp into a local date (which NMP shouldn't ship; apps should create their own in their rust app code) and a pubkey\<->bech32 encoder/decoder

2026-07-09 13:26, Claude Code session `b27e1870-72fa-4315-b66c-dd5a2e61a6fe`. The user ruled which conversions belong in reusable code and which belong to apps.

### One way to do a thing

> … there should be one way of doing each thing …

2026-05-19 21:29, Claude Code session `12b3f443-3c2d-4e47-976a-7f4ceab75343`. Set a recurring architectural-polish loop (repeated verbatim at 2026-05-19 21:31).

> if the idea is to make addSigner have a make_active: bool then signInNsec/SignInBunker are irrelevant, isn't it?
>
> only create account should publish a kind:0 and kind:10002 -- that's ltierally what create account should be: create account = generate key, publish kind:0 and 10002 + call addSigner

2026-06-03 09:37, Claude Code session `d8869714-0ee5-4fe3-94db-1efd068b1c58`. The user said make_active makes signInNsec/SignInBunker redundant and defined create account.

> my question is: is there stuff we can remove from a competing implementation? do we have a "better path and a worse path" where we should remove the "worse path" entirely? the idea is to have a single way of doing things and not a bunch of options if the other options don't have a very good justification. …

2026-06-16 06:49, Codex session `019ecf1e-8d78-7220-97ec-81ff80f347fb`. After an agent review of NMP's default composition (`nmp-defaults`) and a competing web path.

> the a for x and b for y has beaten us in the past many times -- why isn't it UniFFI for everything? shouldn't iit be?

2026-06-29 06:55, Claude Code session `3c942260-311d-4e00-8bcc-204045ea87b3`. Asking why bindings are not UniFFI for everything.

> … "one door out of eleven"??? that worries me more than anything -- why are there "eleven doors" doing the same thing?
> …

2026-08-17 10:08, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user reacted to "one door out of eleven".

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, but primitives should be carefully designed instead of, for example, having many different ways of construting an event.
>
> In current nmp parlance (not that this needs to carry over, and we probably shouldn't have code samples in this spec other that obvious pseudocode (we don't want implementors to overfit on reusing bad mechanics from the spec or from current nmp's codebase [we should make this an explicit mandate: just because it was implemented or named in one way in current nmp doesn't mean it's right, if it were a source of correctness we wouldn't be needing to rewrite the whole damn thing!])
>
> const event = /* event coming from an actual relay in some way */
> const newEvent = new EventBuilder(kind: 1)
> .content("hello {}", bob) // this makes the bob user get replaced with hello nostr:nprofile1.... and bob's pubkey to get properly p-tagged
> .tag(event) // this makes nmp tag the event properly, including automatically adding relay hints, pubkey hints, etc.
> .sign(mySigner)
>
> or perhaps, for example, nmp-reactions crate provides a nice: reactions.react(event, "👍") with perhaps an optional `, as: mySigner` and with automatic publishing or it could also be reactions.react(event, "👍").as(mySigner).publish()
>
> but this react function wouldn't roll it's own functionality, all it would be doing is packaging the right primitives
>
> const newEvent = new EventBuilder(kind 7).content("👍").tag(event).sign(mySigner).publish()
>
> again - this is all just pseudocode, I'm just making a few points

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Adding a rule to the requirements-archaeology draft.

> This shit is unnecessarily complicated. Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account. …

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. The user ordered a single door for selecting an account.

The user named a duplicate path ("one way", "two ways", "second path", "two doors") in at least 28
messages between 2026-05-19 and 2026-09-03. The ledger keeps their latest answer: `Fava::log_in` is
a second door (2026-09-24, see [fava](fava.md) and [fava-signer](signer.md)). The first door was
`FavaAccounts::log_in`, removed with fava-accounts on 2026-10-28; [fava-scope](scope.md) A28
proposes `Fava::log_in` as the only door for the current identity, for the user to confirm.

### No invented abstractions, machinery or checks

> in general don't preemptively generate type abstractions unless something actually needs it or its
> very clear that something will need it; Intake, FeedConsumer, Report -- are those actual things
> someone implements or are they also premature abstraction?

2026-10-10, current conversation. The first sentence is the rule. The second poses a question
about three proposed names; it is not approval or a contract for any of them.

> 1. is RelayFact really needed? the intended bool is kinda redundant; if it's in the EventRecord as a relay and has a observed_at of null, then obviously that means it is inteded to be published, isn't it?
> 2. this `Report` thing is kind of a clusterfuck imo:
> * Intended -> not needed, just call passing the event, the relay and observed_at: null, when it is accepted call again with observed_at: now()
> * Observed -> why? the publisher does have the event, so it doesn't need to just send the id, otherwise, for example, if this is the first time the event is stored by the cache and all we're giving it is the id then the event cache won't have the event to keep it even though it knows the event is in some relay and that the event should be stored! absurd!

2026-10-12, current conversation. This explicitly rejects the redundant `RelayFact.intended` and
id-only `Report::{Intended, Observed}` forms; it does not approve a replacement report API.

> this is completely stupid and totally hallucinated.. this is not a real thing and specially should't live all the way down in the kernel -- completely YAGNI

2026-06-03 09:34, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`. The user called it hallucinated YAGNI in the kernel.

> no, its completely stupid... ANY type of debounce should be implemented by an app if the app thinks the user is retarded.... debounces like "the user might be a moron and tap the button twice" should not be in the kernel!

2026-06-03 10:09, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`. The user said debounce belongs in apps, not the kernel.

> insane how you were about to create a rube goldberg machine for something that would be so fucking simpler as to send "#i" in machiner that already existed -- there's a lesson for you there somewhere -- I wonder if you are going to do something about that lesson or just say "oh yes, wow, you're absolutely right" and move on with your fucking day

2026-06-18 21:53, Codex session `019edc92-b628-7ce1-be8a-c3d1013f2969`. Agent was about to build machinery for #i instead of sending it through the existing path.

> this is all wrong -- this is so wrong -- this is terrible design
>
> the thing that wants to show the fucking reply count should just say "give me replies"
>
> no "buckets", I don't even think this shit nmp-relations bullshit should even exist -- what happens when the app creates 40 different "relationship" concepts, for example a bookmark of a certain type, or a mute, or whatever the fuck might be! Are you going to add 50 fucking properties to your shit EventRelationSummary???!?!?! This is such insanely bad design! you are trying to put scaffolding around something that is as fucking simple as "give me reactions to this event" and let the fucking thing that know what a fucking reaction tagging looks like deal with this shit!

2026-06-30 07:36, Codex session `019f174d-3648-7021-a77d-615bdcb61071`. The user rejected the relation-bucket summary crate in favor of asking the owner of each concept.

> > Even if a materializer callback blocks forever, the engine must continue and shut down.
>
> THiS IS FUCKING STUPID! THIS DOES NOT EXIST,  IF A CALLBACK BLOCKS FOREVER THE DEV SHOULD FUCKING FIX THE CALLBACK NOT ADD SOME FUCKING INSAME MACHINERY TO PROTECT SOMETHING RETARDED!!!!

2026-08-15 07:02, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`. The user rejected protection against a blocking callback.

> WHAT?! are you kidding me?! jesus christ; "public" is COMPLETELY hallucinated. Completely!
> …

2026-08-17 21:27, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user reacted to a hallucinated "public" concept.

> this is 100% not needed. 100%. Complete deletion. Any type of "persistence error" is completely fine to just lose the data.

2026-08-18 20:29, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Reacting to a proposed persistence-error mechanism.

> …
>
> I only want to be asked for features that we want to support, and I want about the minimal design that would cleanly get us there, and before adding a bunch of crap like all these "fail safety" bullshit, I want to be asked whether it's worth it or not (with enough context to actually make the call)

2026-08-18 20:39, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Instructing after the publish-queue design review.

> send 10 sonnet agents to review more violations of that category I told you about before, shit validating stuff that is outside that crates' domain and stuff that is completely yagni validations -- always err on the side of validating LESS than OVER-validating delegate-minimal as they come back with their findings make a pad with a LIST of findings, not one million fucking words -- something I can quickly scan -- and no fucking jargon

2026-08-26 12:52, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. The user ordered a review of validation outside a crate's domain.

> btw, there's a ton of invented "checks" that are totally made up, 4096 blah blah, 4kb of blah blah -- maximum amount of tags -- you've mentioned a bunch of this shit. if those stupid limits are there because of some stupid rust thing that requires having some limits, I'm fine with keeping them I would rather we don't but ok, whatever, if we must keep them, we keep them -- but if we can get rid of them that would be a lot better. …

2026-08-26 13:30, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Ordering an audit of invented limits.

> … this violates the "don't over-validate things" -- if the developer calls it like that just send it to the relay like that --- minimum validation

2026-08-28 12:57, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The user rejected a falsifier that refused empty and over-bound calls.

> … Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always

2026-09-02 05:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's flag that a per-relay list is unbounded if an app authenticates many accounts.

> absolute bias towards validating what is strictly necessary.
>
> validating if an event has the right nostr signature is important for the protocol.
> validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them …

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The user wrote the validation rule for the architect prompt.

> but if there is some limitation we add because it makes something in the design way easier maybe it's worth the rigidity in terms of simplifying design

2026-09-03 08:19, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Five minutes later, qualifying the validation rule for limits.

"YAGNI" appears in at least 16 messages between 2026-06-03 and 2026-09-01, and "made up"
or "hallucinated" in at least 27 between 2026-05-27 and 2026-08-27.

### Nothing internal leaks across a boundary

> recall the WHOLE point of what we're doing here is to ensure that making a client using fava is a good developer experience; any blocker should be an immediate stop; not building machinery around fava problems

2026-08-24 06:32, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. Reacting to an agent building machinery around a fava problem.

> 1. anything that requires an app calling `.materializers` is a failure -- just fyi.
>
> 2. let write = fava.by(my_public_key).publish(edit)?; => the `.by(my_public_key)` is OBVIOUSLY completely unnecessary, right????
>
> 3. `bookmark_event` should just receive an event object, from like an observer or something -- only a single fucntion, regardless of replaceable or not.
>
> 4. no to `BookmarkListEdit` -- I think the add/remove is good enough I think.

2026-08-25 15:48, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Four rulings on the bookmark API; the first says an app calling `.materializers` is a failure.

> if something sucks on fava stop -- nip29-test is just a DX tester of fava -- you shouldn't try to benf nip29-test to work around fava suckiness -- we want to fix fava

2026-08-26 14:17, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`. The user said an example app is a DX tester of fava and is not bent around fava's faults.

> saved_group_list_materializer is also pretty fucking obscure... anything "materializer" provided by fava should be something that fava handles and consumers shouldn't know about -- only apps that provide their own materializers should have to know what "materializer", a pretty low-level primitive, is about.

2026-08-29 16:44, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`. The user set the rule that fava-provided internals stay hidden from consumers.

> the point was to avoid applications having to know what something as internal/obscure as "materializer" from being something they need to handle/know about.
>
> that was it.

2026-08-29 17:51, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. The user stated the whole intent of the request that the agent over-expanded.

> ask a sonnet agent to give you a tool  locally only to you to add/edit/remove rules -- they should be kept in a markdown file in ./examples/docs/rules/README.md and ./examples/docs/rules/\<slug>.md …

2026-09-01 11:36, Pi session `01a05c2e-ccd7-7a8f-bc6e-abde8c661f3a`. The user set up a rule store; their sample rule reads "Never bend the E2E app to accommodate bad Fava DX".

> … "Nothing leaks into the app" => yes, maybe more like "internal names and procedures leaking into the app are signs of weakness and must be examined profoundly" …

2026-09-03 08:30, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The user edited a line in the architect-agent prompt.

### Simplicity, and size as a symptom

> also incldue in your goal reviewing that all hte internal complexity is seriously justified, red/blue team it, don't take existing infrastructure for grantes/settled as an itnernal design decision -- LLMs tend to violate YAGNI principles constnatly and overcomplicate simple things.

2026-06-28 12:01, Codex session `019f0dc3-5b56-79d1-a14b-5746c93e5879`. Adding YAGNI and complexity red-teaming to the goal.

> the more modules we are able to remove, the less the kernel and crates and all that has to do without losing overall features, the better -- usually in architecture less is more, don't you think?

2026-06-28 14:06, Codex session `019f0dc3-5b56-79d1-a14b-5746c93e5879`. Stating that fewer modules is better.

> I want you to keep in mind $cohesive and $simplify guidelines; complexity and indirections should really earn its keep -- we should lean towards not violating YAGNI rather than too early acceptance of adapters and complex abstractions "just in case". While retaining a sound architecture.

2026-08-13 20:33, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`. The user gave the rule for the nmp-core and decomposition work.

> didn't you literally just read a document saying that LOC shouldnt' be the fucking metric to pursue?! responsibilities, coupling, that's the fucking thing that matters -- why are you fucking talking about fucking LOC as if that was the relevant fucking thing you retard?

2026-08-17 10:44, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user rebuked an LOC argument.

> The NMP codebase is a fucking mess of a bunch of fucking bullshit. I need you to help me determine what must go and what needs to stay. I don't wanna trim around the edges. I want to remove actual functionality, actual guarantees that are building a bunch of machinery that is really, really not worth the effort.
>
> The process I imagine is that you send a bunch of sonnet agents to explore for large complex machinery, concepts with a lot of surface, or stuff like that, everything is a candidate to be removed. There's way too much bullshit and we need to clean house. Give me some ideas. I actively want to drop complex features and guarantees that might not justify the insane complex design for a minor gain.

2026-08-19 08:18, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Starting a whole-codebase cut list.

### God crates, state ownership, state machines

> (assuming that 1142 is what that is about, i.e. about making crates more narrow instead of having a huge nmp crate that does all, like perhaps querying should be one crate, publishing should be another crate, stuff like that? I don't know; you tell me)

2026-08-15 10:06, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`. The user described narrower crates instead of one huge one.

> yeah, I mean, I think a proper API makes sense, but just because it lacks the proper API doesn't mean it shouldn't split -- it literally means the opposite: the fact that a proper API making crates usable outside of it is precisely what we want to be able to have a proper build system. 
>
> But maybe I'm totally confusing the mental model I have in mind and crates are more akin to npm packages or libraries and it's fine for nmp to be just one huge gigantic mess of things, my instinct, as a non-rust developer, make the non-split-crates sound like a bunch of spagetti code with no clear responsibilities and boundaries.
> …

2026-08-15 10:17, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`. The user argued a missing API is a reason to split.

> all this mutations-happen-everywhere is part of why I've been pushing and pushing you to break these huge crates into way smaller pieces that follow SRP -- is that something that's still in our north star of where we're headed or isthat completely lost?

2026-08-17 10:36, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user tied the crate-splitting push to mutation everywhere.

> let me be clear; I will push very hard against a "just fucking keep it in nmp-engine" -- if that's the call there better be a good defense on how it will have a very bounded way of not getting state and responsiobilities intermigneld all over

2026-08-17 17:12, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. The user said keeping it in one engine crate needs a defense of bounded state and responsibilities.

> …
>
> the design should seriously fight against accepting huge crates or modules that expand multiple responsibilities and instead, when necessary, favor thin composition of carefully design external interfaces with clear repsonsibilities boundaries and state ownership. Imperative programming should be highly fought against (pragmatically, not dogmatically), but we want to lean towards signals, functional programming, and state being locally consistent and clearly owned.
>
> > One shared identity path (REQ-ID-007 — the known debt). NIP-29 group operations must resolve "who's authoring" through the same path plain publishing does — post(group, as: alice)
>     works like follow(bob, as: alice).
>
> let's ensure that, just because today's it's not implemented in this way (SPECIALLY because its not implemented this way!) that the spec does gather that we want signing to go through one door instead of being something that each part has to figure out.
>
> Let's ensure that the spec also captures that we want stuff like a crate that is able to provide this nip02.follow(bob) or nip29.bookmark_group('groupid', ['relay1']) / nip29.bookmark_relay('relay2') and the antagonist .unfollow, .unbookmark_...() and other fucntions like that, or nip65.add_read_relay() or blossom.add_media_server('https:///...') and that building this functions should be built using primitives of the delta publishing thing that captures the intent and then each module (nip02, nip65) can navigate *how* to apply these deltas.

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Reviewing the requirements-archaeology draft.

> … OH my fucking god!!! this should be SIGNALS! the connection moved from a state where the authentication was requested to a point where the authentication is either rejected by the policy or accepted by the policy, when it's accepted by the policy changes into authenticating and it either fails or succeeds, if it succeeds the connection is now authenticated as alice; the publishing resumes because the connection moved on to the state it wanted; if the connection had moved to state authentication rejected (by the policy) or authentication failed (by the relay) then the publishing goes into failed because authentication was requested to publish and the authentication didn't happen
>
> basically the publisher receives ok, failed, auth-required and goes into "I need to see a change in this connection's authentication state" and carries on from there.
>
> this is not so hard; it's a state machine with signals. …

2026-09-01 14:30, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The user explained how publish, auth and connection state relate.

> yes, because even thogh I said like a million times that all this shit should just be state machines and signals you keep ignoring me and building stupid fucking garbage coupled everywhere

2026-09-01 15:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The user named the recurring violation: coupling built where a state machine with signals was asked for.

The concern is who owns state and what mutates it, not how many crates there are or whether a
dependency exists today. "State machines" or "signals" came up in at least 6 messages (2026-08-18
to 2026-09-02).

### Naming is design

> do't call it "Note record"! nip-10 tagging is for ANY event kind, not for "notes" (i.e. kind:1) -- call it Event!

2026-06-03 11:02, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`. The user objected to naming a NIP-10 type after notes.

> yeah, I hate "atom", I hate "lane", "generation", "demand" these are terrible terrible names

2026-08-19 09:11, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Reacting to internal names.

> I want vocabulary entries to require an actual signature from my pubkey.
>
> make a simple webapp that loads vocabulary and uses nip07 to sign with my pubkey fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52, the events should be kind 9999 with markdown content for the description of the thing and [ "name", \<name> ] for the name of the thing.
>
> That way your fucking agents can't fucking fake my approval

2026-08-23 19:37, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Requiring signed vocabulary approval.

> ContactListError is absolutely retarded: "A typed refusal for an invalid event-level boundary before NIP-02 row decoding begins."
>
> so it's an error at the event level BEFORE nip-02 decoding starts... ok? so it's an event level error? and how is that remotely related to contact list/nip-02 then? that would be at a
> lower level type of error... or are we going to literally have a single error for every event type? GroupMetadataError, ShortTextError???? this is absolutely stupid
>
>

2026-08-23 21:34, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Reacting to a ContactListError type.

> actually it is approve all names, because agents make up complete bullshit and yagni shit and names is the best ROI in identifying when something smells bad -- I don't need to read an entire spec to realize when a name feels weird, broken, inventing fake concepts, duplicating shit or adding unnecessary complexoty

2026-08-25 16:33, Codex session `01a039bd-5819-76c3-80dc-0f577b0d9df0`. Ruling on approving all names.

> by the way "materializer" is such a horribly obscure name -- isn't there a more mundane, simpler, more upfront, less pretentious name?

2026-08-29 19:06, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. The user asked for a plain name for `materializer`.

> there are some names that are very obscure like "Core", right? a name like Core is not good because it can mean a million things

2026-10-01 07:48, Codex session `01a0f66e-9ce2-7193-9794-20567169c8a2`. The user objected to
the private subscription type `Core` because the name does not identify its responsibility.

### Clean break, no exceptions

> "legacy"?
>
> this is fucking unreleased code!
>
> No legacy! clean code!

2026-05-20 07:50, Codex session `019e444c-a882-7863-b56c-936bde64af9f`. Reacted to the word legacy in unreleased code.

> rule-of-thumb: always do the right thing, never concern yourself with "migration", "breaking change", and just upgrade the apps we have using NMP manually every time to use the latest stuff

2026-06-13 19:49, Claude Code session `027459be-7102-4e1a-b6d4-02e8e7863642`. Stated as a general rule while triaging needs-decision issues.

> I dont give two fucks what a fucking ADR says -- is it a good idea or not? I think it's probably not

2026-06-30 09:24, Codex session `019f17c6-74bc-74d1-8342-f5c4b7459b46`. The user rejected an ADR as justification.

> … 3. nmp doesn't know what 'remove user from group means', but nmp-nip29 crate does and must provide the group.publish.... group.remove_user.... group.join_request... -- and no, it's not "additive" in the sense that we can avoid shipping it during this current effort; it's IN SCOPE. …

2026-07-28 21:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. The user answered numbered points on route preview, NIP-29 group operations and dirty code.

> nothing is "sanctioned" -- every bullshit that is sanctioned is some hallucinating agent taking the easy way out

2026-08-18 18:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user rejected sanctioned exceptions.

> just fyi, and you should make sure this is in agents.md, there are no public consumers and we are in the very early stages of designing fava -- so we SHOULD lean in on breaking interfaces and NEVER concern with changing architecture, design, interfaces, expectations, etc

2026-08-24 11:12, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. Telling the agent what to put in agents.md about consumers.

> revise, revise, revise; just because something is *currently* designed as X doesn't mean is the right way. just because something is *implemented* as y, same thing.
>
> "current impleemtnation", "current tests", "current consumers" have literally ZERO bearing on what is true and what is right. …

2026-09-03 08:10, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The user ruled that existing code has no authority.

"legacy", "backward compatibility", "compat" or "deprecated" was the subject of at least 37 messages
between 2026-05-20 and 2026-08-29, "technical debt" of at least 17, "hack" of at least 29. A
document, an ADR or existing code is never the reason.

### How the boundaries are enforced

> we need to come up with some kind of guarantee that nesures that there's no polling or business logic where it doesn't belong -- can we integrate something that prevents merging to master or something like that unless a codex or claude code opus signs off on no architectural violations?

2026-05-21 20:58, Codex session `019e4bf6-c04e-7d93-a0bb-4da694c4330f`. Asked for a merge gate.

> so where does the enforcement live? in agents looking at a fucking ADR and praying they heed it?

2026-06-30 07:26, Codex session `019f1760-47e7-7981-82b1-ae3af811c79f`. The user asked where enforcement lives besides ADRs.

> in a background agent -- explain to me why `nmp crate-ownership` didn't show nmp.home.feed -- the idea of having this crate-ownership thing was to be able to easily audit all the stuff that is provided by crates to very quickly identify when something that mkaes no sense starts being exported by something in an nmp crate -- this is important -- the framework should prevent rogue strings like "nmp.feed.home" from existing without them appearing on crate-ownership.

2026-07-01 12:25, Codex session `019f1c9f-048f-7613-bf1a-c63fb46bd780`. The user said the framework must surface rogue strings in crate-ownership.

> read 2607 -- this is not quite what I had in mind -- the idea is that a projection-key/action/schema MUST be declared for it to be usable -- not that crate-ownership would audit it but rahter that NMP wouldn't even compile or be able to merge if something like this exist in a crate without being explicitly declared.
>
> But let me know if I'm taking it too far and a strit guard like this would have performance or insane complexity concerns -- what I want is to lean in as much as possible on strict stuff that can be circunvented by rogue agents

2026-07-01 13:17, Codex session `019f1dd1-07da-7650-ac6b-b1c2c383c0f1`. The user said undeclared keys must not compile or merge.

> precisely for all these fucking stupid validations is why I want to have a list of all the symbols in the whole codebase; because you constantly add shit that's just not fucking needed!/reload

2026-08-24 14:02, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. On why they wants the full symbol list.

### Recurring violations

The patterns agents kept committing, in the user's words. Each was corrected in more than one
session, and most in different eras.

**A second door beside the first.**

> nmp_app_add_signer_nsec as a new function when we already have nmp_app_signin_nsec???

2026-06-03 20:25, Claude Code session `f1b740a8-d601-4b63-8633-072c83a6de22`. The user reacted to nmp_app_add_signer_nsec beside nmp_app_signin_nsec.

> /fork this is also incorrect -- the goal of this "the people I follow" was not to create a new door -- the goal was to have some kind of marker like authors: [$PEOPLE_I_FOLLOW] -- and $PEOPLE_I_FOLLOW would be a reactive value that recompiles the filter on changes -- the app wouldn't need to know what $PEOPLE_I_FOLLOW expands to nor when some reactivity causes the filter to create a new subscription because someone was followed/unfollowed -- this is yet another bug that we must also investigate and file -- we even, at some point and I think it was captured in a github issue at some point or in some doc (send a few sonnet agents to investigate) the idea of $PEOPLE_I_FOLLOW as a magic variable, this could also be expressed as what NDK svelte calls $metaSubscribe where a nostr filter is dependent on the result of another nostr filter, in that sense `kinds:[1], authors:[result({kinds:[3], authors:[$CURRENT_USER]}, (event) => { event.map((e) => e.tags.all("p") ) } )]` (this is just pseudocode to illustrate the idea of a persistent subscription for kinds:[3], authors:[$CURRENT_USER] gets translated into a subscription for kinds:[1], authors:[\<everyone-in-the-p-tag-of-the-list>] -- which could be used as well for any kind of other subscription, for example a feed of the posts from people that are in a mute list, or a feed of the posts of people that are in follow packs of the people I follow)

2026-06-25 21:00, Claude Code session `44730485-3ee0-46c4-b06a-5037afca5b0f`. Agent proposed a new door for 'people I follow'.

> 7 write doors? yes obviosuly that's bad -- what 7 write doors?

2026-08-17 10:49, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. The user asked which seven write doors exist.

**Hardcoded relays and pubkeys in the shared layer** (NMP; 2026-05-18 to 2026-06-18).

> damus shouldn't be hardcoded ANYWHERE -- I said this A MILLION TIMES ALREADY! the relays are to be provided by the app side! including the indexer.
>
> Chirp, and any other NMP app should have in settings a place where the user can configure the relays they want, Chirp happens to default to using purplepag.es for the indexer and wss://r.f7z.io as the app relay. That's it!
>
>
> deploy a background agent to work on fixing all this!

2026-05-19 08:17, Claude Code session `fd8095ba-6ff1-4552-9ee1-5b6e79f1bb53`. Reacted to damus hardcoded in the framework.

**Polling** (at least 13 messages, 2026-05-17 to 2026-09-03).

> fan out a team of agents to check if there's any polling anywhere in the codebase. I hate polling and I think its a total disaster and should not be used ever anywhere

2026-05-19 21:09, Claude Code session `cb671af9-5784-4174-9c3d-d10151d9fb01`. Ordered a search for polling.

> strict "nothing should poll", if something polls or would be better if it polls, 99% of the time there's a better design to be had

2026-09-03 08:03, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The user added the no-polling rule to the architect-agent prompt.

**Legacy, compatibility, "for now", "temporary".**

> "for now"... if you understood how much all your "for nows" (which mean, "I added technical debt because i'm lazy") bother me you would never say them again

2026-06-03 10:58, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`. The user said 'for now' means technical debt.

> "temporary"... there's that fucking word again... "temporary".... also known as "technical debt because I'm too lazy"

2026-06-30 09:26, Codex session `019f17c6-74bc-74d1-8342-f5c4b7459b46`. The user rejected "temporary" as technical debt.

**Inventing requirements, states and machinery.**

> use /Users/pablofernandez/src/proactive-context/target/debug/pc recall dump to get all the recent (last 48 hours) worth of requirements actually created by the user; the existing agents created a lot of bullshit requirements that were captured in the github issues that are completely beyond the requiments stated by the user -- with a lot of completely uncalled for complexity. use the deep-research skill

2026-08-15 07:28, Pi session `01a00451-2510-7459-854f-50707bc870cc`. The user said agents wrote requirements into issues far beyond their words.

> tkae a fucking look at the insane state of this pad dude, just fucking ahve a look at it -- literally -- read it -- and realize the INSANITY of how complex something that should be simple has become due to the INSANE AMOUNT of fucking bullshit, complete harmful stupid validations, this document is ontiself a testaemnt of how bad you are fucking things up

2026-08-24 13:53, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Reacting to a pad growing with validations.

**Growing a small request into an architecture change, or a PR that keeps growing.**

> don't you think tha a new architectural boundary should require EXPLICIT checking with me? look at how we started: I told you a "materializer" namespace is kinda too abstract of a concept for end user: that led you, without ANY type of check in with me AT ALL, to BLINDLY modify the architectural of the whole system???!??!?!
>
> I'm genuinely curious. Don't run any tools -- only answer. Objectively. No apologies.

2026-08-29 17:51, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`. The user objected to a naming complaint turning into a new crate and architecture.

> what would be the line that would have caught this and prevent a "Once the architecture test rejected kind-specific code inside fava, I treated the new crate as the logically necessary continuation" to modify the architecture without any design? it just might be that having materializer is preferrable to completely changing the architecture, so your following of an order that initially looked like it had a certain small implication to the codebase was moved into something with a massive implication without any type of push back. …

2026-08-29 17:55, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`. The user asked for a general rule against narrow-request paperclip-maximizer behavior.

**Treating the document or the current code as the authority, and not reading either.**

> no, this is all app-level fixes -- apps, like chirp, when they want a subscription based on the current user's followers should literally say something like "give me kinds x for the people the current user follows" -- not explicitly pass the list of cunrrent user's follows -- that way NMP can own the reactive updating of the list of follows -- i.e. if a new kind:3 from the user is signed in a different device, the kind:3 comes in through the regular flow (i.e. since "give me kinds x for the people the current user follows" opened a subscription for "who does the user follow?" a new kind:3 with an updated list of p-tags is retrieved, which recompiles the "who does the user follow?" part which reactively changes the shape of the "give me kinds x for the people the current user follows" without the app having to know anything or do anything explicit for this -- it all automagically happens.
> …
> I literally already requested this behavior so many fucking times I'm sick of typing it -- is it really not captured anywhere in docs and in the behavior of nmp? …

2026-06-19 13:03, Claude Code session `e6b44a84-8cfc-48b2-863a-58382398b5df`. Agent had the app pass the follow list explicitly.

> I hope you are not saygin that because something exists in some fucking current shape then that's the right fucking design because I'll kill myself

2026-08-17 15:30, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. The user rejected "it exists" as an argument.

> ah great, so your solution to 10 fucking fuckups of the exact same category is "I'm going to prompt harder"... wow.... great.... really, really behavioral science level shit there, fucking retard

2026-08-17 21:39, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user rejected "prompt harder".

> … 4. send one -- or many -- opus agent to review all docs -- not "grep" them, and contrast them with all the findings, both these heuristics, and to read all the markdown files that had been produced now to ensure that things are properly explained -- I want to avoid partially-hallucinated content in these reports. Actually fucking read them; the amount of times I had to re-explain something to you after you had told me something completely incorrect only to turn out that you hadn't looked at the code right and hadn't looked at documentation AT ALL -- I want to completely avoid that.

2026-08-18 10:35, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The user specified reading docs, not grepping.

**Unexplained internal terms in answers.**

> btw, I skimmed fava/2026-08-cross-crate-cleanup-proposals and oh my god, it's very hard to comprehend with all the jargon and the super long lines and wondering sentences and zero examples illustrating what things mean.

2026-08-24 20:10, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Reviewing a cross-crate proposals pad.

> jesus christ this is a fucking bible! this was supposed to be something I can fucking quickly skim!!!
>
> Structure it like, for example:
>
> # fava_simple_groups (module)
> \<short, no jargon, to the point, description>
>
> (things that belong, inside fava_simple_group like fava_simple_groups::SimpleGroup
> ## SimpleGroup
> \<very short description>
>
> (things that belong inside that, like fava_simple_groups::SimpleGroup::from_relays
> ### from_relays
> \<very short description, like "builds simple group object from group id + relays">
>
> #### parameters
> * **id** \<type> - group id
> * **relays** \<type> - relays
>
> #### errors
> * **SimpleGroupConstructionError**
>   * **EmptyId** - id was empty
>   * **EmptyRelays** - relays was empty
>
> #### usage sample
> ```rustc
> let group = fava_simple_groups::SimpleGroup::from_relays('123', ['wss://relay1'])
> ```
>
>
> * remove filenames.
> * "The pure public crate boundary for simple-group queries, event preparation, state decoding, saved-list queries, and saved-list edits. Composes protocol semantics over neutral query and write contracts without owning observation, provenance, routing, signing, storage, publication, or lifecycle work." => this is insanely obscure and insanely long. I should be able to understand what it is at a fucking glance! Maximum 20 words or so, ideally less than that.
>
>
>
> delete this current pad and make a new one.

2026-08-26 11:39, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Reviewing the README pad layout.

### How a proposal describes ownership

> Why on earth are you answering about what CURRENTLY exists? how on fucking earth is that
> relevant to what NEEDS to exist in the proposal??!?!?!??! I literally already fucking told you
> this earlier!!!!

2026-10-10, current conversation (exact time and session id not available). The user rejected an
agent answering a proposal question by describing current code instead of what the proposal
needs to define.

> … Why don't you write the proposal from the point of view of the different crates, what they
> know, what they do, what state they own, what they listen to and how they react. For example,
> how fava-publications behaves when the scope has cache: off should be in the spec of the
> fava-publications section, how fava-publications handles internally the different flags and
> scenarios, etc, completely irrelevant to all other crates/modules.
>
> And we don't need to get all the 100% of the fucking details and nuance of how crate x behaves
> under condition y... the important fucking thing is to nail down the overall architecture and have
> the capability to start fucking working on the different components one by one. You keep
> insisting in trying to capture the fucking super nuanced details of every single fucking corner
> case that are absolutely local things to each crate and can be refined fucking later!!!!

2026-10-10, current conversation (exact time and session id not available). The user rejected a
proposal organized by cross-cutting scenario — the example given, one flag meaning one thing for
one area and something else for another — in favor of one section per crate stating what it owns,
does, and reacts to; a proposal does not need every crate's internal nuance and corner cases, only
enough to settle the architecture and start building each component.

> ideally the proposal is focused on the external stuff; describe what each crate owns, does, etc,
> but, for example, how fava-events' internal multiplexer is defined is completely irrelevant to
> the overall architecture of the system -- and I'm using fava-events' internal multiplexer (i.e.
> the "matcher" thing) exclusively as an example; I'm just saying, the proposal needs to be very
> strict on explaining what each of these crates owns, what it does, what it cares about in terms
> of external state transitions, inter-crate communication, public interfaces each crate does
> provide, what each crate consumes of other crates' public interfaces, etc, etc, but the extreme
> specifics of "what's the algorithm of how the cache behaves when an unsigned event is reported"
> is completely irrelevant to the overall design.

2026-10-10, current conversation (exact time and session id not available). Same correction,
generalized: a proposal is strict about each crate's owned facts, state transitions, and the
public interfaces it provides and consumes; a crate's own internal algorithm (the example given,
fava-events' internal matcher) is not part of the architecture description. This is about how a
proposal is described, not approval of any proposal's content; see also Clean break, no
exceptions above and [Documentation](meta/documentation.md).

> this document is so unnecessarily long... there's so much fucking preamble, so much descriptions
> of what things are not... the entire first paragraphs are some meta comentary about what the pad
> is about, there are entire paragraphs and sentences in the different sections describing things
> the crate is NOT. it's absolutely ridiculous; does that mean that if fava-publications does NOT
> say it is NOT a dinosaur that fava-publications IS a dinosaur? what about a calculator? is
> fava-publications a calculator? it doesn't say it is NOT a calculator.... it's absolutely
> retardedly ridiculous.
>
> and now you will probably just overfit and literally remove the few couple things I pointed at,
> you might even write that fava-publications is not a dinosaur... instead of producing a document
> that actually clearly focuses on describing the architecture properly without fucking bullshit
> that you just keep parroting

2026-10-10, current conversation (exact time and session id not available). The user rejected a
proposal document full of preamble and meta-commentary about the document itself, with sections
that describe what a crate is not rather than what it is — a document does not need to say a crate
is not a dinosaur, or not a calculator, to avoid being one. Pointing at specific offending passages
is not a request to remove only those passages; the fix is a document that describes the
architecture properly, not a narrower patch of the same pattern.

> and you even included ALL the fucking crates instead of focusing on fucking the crates we're
> working with in this fucking architecture...!! jesus fucking christ, if nothing we discussed
> affects fava-transport-websocket, for fucking example, why on fucking earth are you including it
> on this proposal!!! jesus christ!

2026-10-10, current conversation (exact time and session id not available), a follow-up in the same
exchange. The user rejected a proposal that listed every crate in the system rather than only the
crates the discussed architecture change affects; a crate the change does not touch — the example
given, fava-transport-websocket — gets no section at all.

> I want the fucking proposal to include the public interfaces of the relevant crates; the
> bullshit one you had showed me before didn't include them -- make sure the one you propose
> actually PROPOSES what the public interfaces would be like; doesn't need to be absolutely
> exhaustive but it should give me a good sense of whether it's heading in the right direction

2026-10-10, current conversation (exact time and session id not available), a further follow-up in
the same exchange. The user rejected a proposal that described crate ownership without proposing
any public interface; a proposal must actually propose the relevant crates' public interfaces —
meaningful enough in its inputs, results and shapes to judge the direction, though not necessarily
exhaustive. This is writing guidance for a proposal's contents, not approval of any API or runtime
change.

### Changes of direction

**Where an app lives.** On 2026-05-29 the user proposed keeping an app's iOS, Android, TUI and
core crates together; on 2026-06-28 they moved the app out of the library repo. The later
statement holds: an app is not part of the library. In fava2 the example apps stay in `examples/`
and prove the library ([E2E apps](e2e-apps.md)).

> add it to the backlog as a priority item -- I think it should be apps/app-name/{ios,android,desktop,tui,web} and the core and other assisting crates should be in apps/app-name/crates -- thoughts?

2026-05-29 11:20, Claude Code session `16ca6097-5734-4d49-8b9a-0a20d42a324b`. The user proposed apps/app-name layout.

> having chirp in this codebase instead of on its own repo has been biting me in the ass too much -- I want to move it to its own repo -- do it -- start by completely removing the code and moving it to ../chirp -- initialize that repo -- work on the nmp repo in a git worktree and PR

2026-06-28 08:22, Claude Code session `c7d356fd-1696-4dbb-af3b-2ec1f6ee0ef7`. Deciding to move chirp out of the NMP repo.

**Kind numbers in the core.** On 2026-05-26 the user allowed the core to define every kind number.
On 2026-06-01 they wanted the core kind agnostic, and on 2026-06-30 and 2026-07-11 that each crate
owns only its own kinds. The later statements hold.

> kinds should be just defined all in core so that this is kind issue is not a problem.. it's ok for nmp-core to know all the kind numbers anyone needs to know

2026-05-26 21:38, Claude Code session `f26050da-6d8a-4128-9179-4088a9df94b9`. The user decided kind numbers live in core.

> yes, keep the core kind agnostic -- once the ttl-impl PR merges go ahead with driving that all the way to PR+merge -- the sooner we remove two competing paths the better -- CLEAN CODE -- CLEAN ARCHITECTURE!

2026-06-01 18:00, Claude Code session `37035e20-9c1c-418f-88f1-68e464b51ec7`. The user confirmed the core stays kind agnostic and competing paths go.

*Also, quoted above:* 2026-06-30 08:16 (quoted under "A protocol crate does only its protocol").

**File size.** The user set a soft limit of 300 and a hard limit of 500 lines a file (2026-05-17),
ranked line counts below architectural soundness two days later, set 800 lines for documents
(2026-06-30), and on 2026-08-14 called line counts a "vanity metric". The last statement holds:
size is a symptom of a broken boundary, not a target. `AGENTS.md` sets no file-size rule.

> add to AGENTS.md a soft-limit of 300 and hard limit of 500 LOC per file and refactor properly any offender

2026-05-17 20:54, Codex session `019e37b8-2120-7db1-af44-ca20869e95d6`. Set file-size rule.

> Sure, it's good to have LOC count in check, but that stuff is minor, we want to focus on the robustness of the core and crates, on the architectural design and how sound it is

2026-05-19 21:31, Claude Code session `12b3f443-3c2d-4e47-976a-7f4ceab75343`. Ranked LOC below architectural soundness.

> documentation (or anything non-code) is supposed to have a 800 LOC limit -- make that modificaiton in the files where LOC limits are explained and/or enforced

2026-06-30 09:29, Claude Code session `e04c28ff-79ce-4483-b89b-29471cf53934`. The user set an 800 LOC limit for non-code files.

> your Gist about the refactor is totally focused on LOC reduction; that's more like a vanity metric, LOC going down is a sign of progress, but it's not the real interesting part -- what we want is simplification of the codebase, improvement of architecture, SRP improvements, reduction of coupling and any of those proper architecture engineering stuff.
>
> not just LOC comparisons.
>
> keep the main thing the main thing!

2026-08-14 07:36, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. The user called LOC a vanity metric.

**Exceptions and doctrine.** The user said "there cannot be ANY exceptions to clean architecture"
(2026-05-23) and that an "exception" signals bad coupling (2026-07-26, 2026-08-18). On 2026-07-09
they asked for a meta-doctrine under which any doctrine may be relaxed, hardened or removed when a
better design is behind it. Both are recorded. They agree on the point that matters: no rule, and
no document, outranks the design being right.

> there cannot be ANY exceptions to clean architecture!
>
> e2e should be driven by agents you control using repl, cli or xcode mcp or whatever
>
> we need to eliminate the exception COMPLETELY (and any other exceptions) by finishing things off, not by hacking a feature gate or removing it because its incomplete!

2026-05-23 14:27, Claude Code session `1670fcb8-f275-498c-975b-8bd912331ded`. Reacted to an exception proposed via feature gate.

> we should fix the doctrine, but should have a meta-doctrine that doctrines are there to prevent bad design from creeping in -- but they should NEVER prevent us from relaxing/hardening/changing/removing doctrines when a better architectural gate or better design is behind a too-strict, too-narrow doctrine.
>
> The doctirne should be a suggestion, overridable when there's good reason to do so -- we shouldn't be so dogmatic in our design!

2026-07-09 13:39, Claude Code session `b27e1870-72fa-4315-b66c-dd5a2e61a6fe`. The user asked for a meta-doctrine.

**Splitting crates.** In NMP the user asked whether crates should be modules (2026-07-03) and,
after the rewrite, pushed to break the god crates apart (2026-08-15 to 2026-08-17) while warning
against splitting "out of dogma" (2026-08-15). The later statements hold: split around state
ownership, not to have more crates.

> should the nmp crates we have be crates? or just modules in a crate?

2026-07-03 19:40, Claude Code session `b55d75fc-6699-4c48-908a-50d152e50d91`. The user asked whether crates should be modules.

> … we don't need to oversplit into a million crates out of dogma, we just want to find the right balance in between one core crate that does 20 different things and 20000 crates where most of them are just faking bullshit middle-manager shit

2026-08-15 10:33, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`. The user asked for a balanced split without oversplitting.

**One end-to-end app for everything, or one area each.** On 2026-08-27 the user asked that each
e2e app exercise the full public API of its crate; on 2026-08-30 they limited an app to one area
and what is immediately related. Both are recorded; the later one governs scope
([E2E apps](e2e-apps.md)).

> even more high level: the e2e app is meant to be possible to be used by a user to do something meaninful -- all e2e apps you build need to exercise the full scope of the public api the crate provides in a meanigful way and in a way a user can EXPERIENCE and actually play with the app. The current e2e literally has no user input.
>
> there's another app, I haven't even tested it, but I asked for it to be a repl. ~/src/test-nip29 iirc --
>
> the idea is that e2e apps is a repl that allows the user to do real things with it
>
> for example I might launch the app and run `/login new alice` and it creates a new key for alice and then maybe `/login nsec1...` (a real nsec) and I get logged in with that nsec and then maybe I can do `/login switch [0|1]` or something like that to switch across logged in acounts.
>
> and for the simple groups example maybe something like `/group create --relay relay1.com --some-more-arugments....` and if no --- arguments are provided the tools ask for whatever it needs proactively with a proper and good repl crate (not hand rolled garbage, we want good UX)
>
> the e2e apps can be run in a mode which can play a bunch of scenarios one by one, basically literally just running commands on the repl, and have some way of checking that things worked as expected. That could take any way you want like maybe a script runs a relay locally, it thens runs a set of commands like /login new and then /relay add localhost and some other stuff for example and maybe for example if a script needs to something like "check if we can reply to some event properly" (which wouldn't apply on the simple groups case, but I'm just painiting a picture) it could do something like
>
> => $variable would put the output of the command of the repl in that variable
>
> > login new alice => $alice // $alice is now alice's pubkey
> > login new bob => $bob
> > relay add localhost // adds an app-relay
> > login switch alice // active account is now alice
> > event --kind=1 --content="hello world" => $alicePostEventId // publishes
> > login switch bob // active account is bob
> > bech32 npub $alice => $aliceNpub // converts alice's pubkey to her npub
> > reply --to=$alicePostEventId --content "hey nostr:$aliceNpub" => bobsReplyId
> > dump // dumps all variables that were captured into output, that way the script that ran all this can perform checks on the relay it launched for whatever it needs -- did the reply from bob have the right tagging? did alice's post went through? whatever. or:
>
> > group create horse --relay localhost
> > group invite horse $alice => $alicesInvite // bob invites alice
> > dump // checks if the invite to alice was published and looks good
>
>
> all these commands are completly made up, what I'm trying to illustrate is that these e2e apps could be a bunch of things at once if we do this right:
>
> 1. a way to try out some fava feature completely as a user and see how a certain functionality can be used for real
> 2. an e2e test that can give us assurances that what we built actually works
> 3. a way for agents to debug in real life what's going on with something, they don't need to mock anything, they can use the literal same program that humans use to get to know parts of fava to see if shit actually works.

2026-08-27 20:24, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. Specifying e2e apps.

> That’s way too big of a surface for a single e2e app.
>
> It should just be account and stuff immediately related to it like publishing publishes with the right account, queries get automatically recompiled when the account switches if it’s using a $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The user limited each e2e app to one area and what is immediately related.

> in the mean time; $openspec-propose via a subagent to modify the simple groups new thing to take just a fucking string and a relay string
>
> the normalization better not be coded in the simple groups; simple groups should obviously know nothing about how to turn the url it received to the relay url -- that belongs wherever is curreltny being done -- $simplify $cohesive $karpathy-guidelines

2026-09-30 14:14, Codex session `01a0f256-4726-7020-b8c7-d2b56c07d1e2`. Adjacent (protocols):
simple-groups receives strings and delegates URL conversion to its current owner; it adds no URL policy.

> err on the side of deleting checks; these checks are too stupid and trying to protect across boundaries they dont own...
>
> … i.e. fava-publisher shouldn't set a bunch of things on the event payload when the event builder crate is in charge of that shit, if it has to set the .pubkey fine, but it should do a bunch of bullshit, ... whoever calculates the event id thats it, we don't need to recalculate to check it, nor manipulate tags or shit, or if a signature is requested from a signer fava-publisher or whatever shouldnt be doing a bucnh of extra checks...
>
> … how this is designed is completely up for grabs and should be as simple as possible; all complexity should be justified

2026-10-01 08:47, Codex session `01a0f28b-b64c-79b0-99bd-da5d5317a8bd`.
Publishing-flow correction: construction and signing belong to their owners, not protective
rechecks in the publisher. The preceding channel suggestion is illustrative, not a chosen API.

> let's stay focused on the subscription/outbox thing but track the '**where should generic event-replacement rules live**' questions wherever we're tracking all these things so we don't lose sight of it

> yes, outbox router shouldn't be doing that check; wherever that check belongs, it definitely doesn't belong in a consumer, and outbox router is just consuming that data

2026-10-06, current Codex conversation; exact UTC time and session attribution unavailable.
fava-router-outbox consumes selected events; the user ruled out its extra replacement check without choosing
the owner of generic event-replacement rules.

> let's start high level in terms of requirements of what fava should provide as public facing UX, the goal is not to create a completely separate product but rather for fava2 to align itself more with providing a robust set of primitives that are so composable that even a relay can be created without rearchitecting things explicitly to support that goal but rather to make fava less coupled with the intent of creating clients exclusively

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
Adjacent (product, fava): ownership and composition must be discussed beyond client-only uses.
This selected no new boundary at the time; resolved on 2026-12-03 and 2026-12-05 (see below and A12).

> this should be up to the adapter that's used to persist this kind of stuff. fava-publications shouldn't know/care about what's the algorithm/storage that keeps this information. We should, initially, have a simple fava-publications-store-json that saves a $app-provided-path/<publication-id>.json with the status -- when something is terminated we can either delete or do some type of period GC on those files or something -- KISS, we dont need something super complex, we just need to ensure that a storage concern/details doesn't muddy the waters of the fava-publications crate (or whatever that existing crate is called)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
fava-publications owns typed lifecycle and recovery facts. The publication store adapter owns their
encoding and file retention; the JSON implementation is a separate crate.

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent ([fava-scope](scope.md)): explicit relay work is additive unless an exclusive set is supplied;
exclusive work consults no routers. fava-scope owns selection and read admission projections.

> right, so in that sense "RetainedEvents" is a too narrowly defined concept; fava-subscriptions multiplexer doesn't care what's the source of an event coming in; so in whatever mechanism an event that comes from wire -> fava-relay -> ..... -> fava-subscriptions and then gets multiplexed into the relevant observers, then the event cache should behave in the same way; not a different "Retained" event type... it's just an event being loaded from a place, isnt it?

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
Adjacent ([fava-subscriptions](subscriptions.md)): the user corrects the proposed publication-specific
input toward ordinary events from sources, including the cache. No replacement API is settled.

> This is just an example, don't think that this feedback applies only to this VerifiedEvent -- what I'm pointing at is that responsibilities need to be owned much more cleanly by the different crates.
>
> no, our own signer's signature shouldn't be checked! you keep trying to add WAY more pre-emptive checks across boundaries that needed! you should ALWAYS default to LESS checks, err on the side of NOT checking things rather than on pre-emptive checking/validating things.

2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2` ([Product](product.md),
[fava-events](events.md), [fava-event-store](event-store.md), [fava-signer](signer.md) and
[fava-publications](publications.md) have the rest of the same message, each against its own concrete
example). General, not limited to the example it was given against: a crate's own business logic
is not to be enforced by another crate's type, and a check belongs to the boundary that owns what
it protects, never pre-emptively across a boundary that does not own it.

> … fava-events -> receives all events, dedups them, handles replacement/deletion/expiry, sends changes (new event, replacement, deletion, expiry) to the event cache and to fava-subscriptions …

2026-10-17 11:26 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Proposed
owner split; the destination typo is corrected next.

> 1. yes, I mispoke there; changes go to fava-observations …

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Corrects
the event-change destination in the proposal above.

> … when seeding, fava-observations asks fava-events for events matching the requested filter, fava-events retrieves from the event cache and the publications. … Yes, fava-observations can own the last matching and final selection. KISS; none of this needs to be 100% perfect: simplicity is preferrable.

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. fava-events owns
shared event facts; fava-observations owns views and final selection; the cache and unfinished
fava-publications match backfill queries.

> update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Target documentation adopts the later ingestion owner corrections without treating
an agent's worker or index representation as a quoted user requirement.

### Actual crate names

> well fucking fix the naming FUCKING EVERYWHERE YOU FUCKING PIECE OF SHIT -- things should be referred to by their actual fucking name consistently!!!!

2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC message time
unavailable. Crates use their actual names in prose, headings, links, diagrams and agent work.
This applies throughout the repository and explanations, extending the earlier README-only
interpretation. Actual Rust identifiers and verbatim user quotations retain their spelling.

### Consumer-purpose vocabulary and coherent queries

> THAT IS NOT A FUCKING CONCERN OF FUCKING FAVA-EVENTS!!!! It's like mentioning "purchaser" in the code of a search engine because you assume that the search engine will be used to search for something to buy. It's WRONG! fava-events doesn't know/need to know what the fuck will happen to the output it provides! it provides outputs! YOU UNDERSTAND THE FUCKING PROBLEM>!?!?!??!?!?!?!?!?

> yes, agreed with all the out of scope findings:
>
> this needs proper fixing, not just removing the terms.

> you are supposed to fixed nouns and knowledge that leaked into fava-events; why the fuck are you proposing a complete redesign of the boundaries and responsibilities of fucking fava-events?????!!

> stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

> Implement the plan.

2026-10-20, current Codex conversation; exact UTC times and session identifier unavailable.
The final instruction authorizes the narrowed correction: fava-events understands its event
inputs and coherent outputs, not an unknown consumer's future action or a source's lifecycle.
This preserves existing observation ownership and does not authorize a broader boundary redesign.

### Observation results and relay knowledge

> 3. why are the relay-association map cloned? all each observation wants to know is the list of events that are relevant to it; if observation A has a scoped "give me events only from relay A" the relay<>event association including relay A is relevant to the fact that the event needs to be provided to the observation, but the relay where it's seen doesn't need to enter the observation list; if the app wants to show a "this event was seen on relays 1, 2, 3, and 4" a different mechanism should be used for this kind of thing

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable.
Relay associations belong to event knowledge and scoped admission. They are not part of the
observation result list; provenance consumers use a separate mechanism whose API is not selected.

### Stored backfill limits and live delivery

> of course not!!! a limit:20 means "give me up to 20 stored events", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. fava-observations limits stored backfills, not subsequent live membership.
fava-subscriptions' EOSE progress neither gates delivery nor closes the observation.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

### Observation delivery and timestamp boundary

> "Same body with a newer relay timestamp" => why on fuicking earth would fava-observations CARE about relay timestamp? fava-observerations should not even receive that information; it's something that *might* be useful for the event cache store to keep, and that's even maybe not that useful, but certainly it's not fucking something that the observations need to know/care about

> "That copying follows from complete, immutable, flat snapshots after every change" => I never asked for this fucking requirement! Who the fuck said that I wanted that?? Why all this hard stuff? why don't we we just tell the consumer "yo, this new event arrived", "yo, this event id x is deleted, remove it", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things

2026-10-22, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message times
unavailable. The user subsequently approved incremental observation delivery with “go ahead”;
[fava-observations](observations.md#incremental-event-delivery) records that proposal's context.

### SQLite storage implementation

An agent proposed parsed SQLite event fields and indexed queries, separate event–relay
associations and additive writes that do not rewrite immutable events, while preserving the
cache contract and measuring ingestion before and after the change. The user approved:

> do it

2026-10-23, current Codex conversation; exact UTC message time unavailable. This is adapter work
within the existing cache boundary; it does not move Nostr interpretation or observation state.

> this should be implemented in fava-nip19, not on fava-primitives; and it should support ALL fucking encodings... not just a couple.... ffs

2026-10-26, current Codex conversation; exact session and UTC time unavailable. NIP-19 codec
ownership is [fava-nip19](nip19.md); shared value definitions remain in `fava-primitives`.

> it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like

2026-10-26, current Codex conversation; exact session and UTC message time unavailable. The
complete request is in [fava-event-builder](event-builder.md). It assigns the construction DSL
and finalization to `fava-event-builder`, while `fava-primitives` owns canonical id calculation.
The DSL and JSON draft input are implemented in `fava-event-builder`.

### Key terminology

> public key is ALWAYS hex
> secret key is ALWAYS hex (and should be called "private key", not "secret")
>
> nsec => bech32 private key
> npub => bech32 public key

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.
The shared vocabulary is specified in [Product](product.md#key-terminology). `fava-nip19`
owns Bech32 conversion; `fava-signer-local` owns private-key signing.

### Limits, relay admission and expiry in the cache's query

> the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.

> an explicit limit wins over a hard cap

> the limit should not be applied by fava-observation, it should be applied by the event cache store instead of by the consumer of it

> it's ok for the event cache to return less on these cases; doesn't need to be perfect -- it should not send invalid events that don't match because of expiration/wrong relays, but the event cache's query is not a hard guarantee that if you ask for x and you get < x that there are no more events. that said, yes, event cache should not return expired events (the cache could be told when an event has expired fairly simply and just delete it, couldn't it?), and yes, the event cache should be told the relays, but the event cache sqlite adapter shouldn't do an expensive join; it should simply return less events.

2026-10-28, Claude Code session; exact UTC times and session identifier unavailable. Recorded as
[fava-event-store](event-store.md) A49; the observation side is [fava-observations](observations.md)
A13–A15.

### Simple-group publication delegates to the ordinary owners

> group.publish(&fava, event_builder).start() -> instead of an .simple_group(...) in the event builder. It sets the h tag (if it wasnt set), and calls with the appropriate relays function so it publishes to the correct relays
>
> no need to change fava.* with simple groups functions
>
> Q2. A, trust what the group's relays return.

2026-11-09, Claude Code session `2d8c4ab5-3119-4060-b120-6b5022b24451`, transcript location
517; exact UTC message time unavailable. `fava-simple-groups` owns its `h` rows and relay
selection and returns the ordinary publication builder. Q2 chooses relay-returned state
without a NIP-11 author requirement. Event, query and publication ownership stays with the
existing generic crates ([Protocols](protocols.md) A13–A17).

> Preserve each relay’s version

> let's agree on what the right design for that fix is; don't yolo/hack it

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The user requires relay A's current coordinate version even when B has a newer
version signed by the same key, while retaining global-newest unscoped reads. The generic
replacement design needs agreement before implementation. `fava-simple-groups` must not own
an alternative event history or replacement engine to supply this result.

> lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message time
unavailable. Temporarily defers the preceding per-relay metadata requirement and the generic
replacement proposal. Its reviewed ownership and lifecycle design is preserved in
[Deferred relay-specific current versions](../notes/relay-specific-current-versions.md).
Core ownership and replacement remain unchanged. Arrival-order selection and event-date
selection are different behaviors; the temporary metadata-view winner was then clarified below
without introducing a second event or replacement owner ([Protocols](protocols.md) A17).

> latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

> not the coordinate itself... the filter...

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The immediate correction changes "coordinate" to "filter". The metadata helper
uses ordinary filtered queries and native `created_at` selection/order; `fava-simple-groups`
owns its NIP-29 filter and typed mapping, not version ranking. The generic per-relay-current
proposal remains deferred ([Protocols](protocols.md) A17).

### Optimistic reads restricted to relays

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
unavailable. Approves the shared cache's temporary intended-relay projection, with
fava-publications still owning publishing plans. The full request is in
[fava-event-store](event-store.md#optimistic-reads-restricted-to-relays). fava-events orders the
updates, fava-observations owns membership, and fava assembles recovery. Confirmed provenance
and current intentions remain distinct.

### Composable relay-serving boundary (2026-12-03, 2026-12-05)

- On 2026-12-03 (current session; exact UTC time unavailable), answering an agent's relay-building
  assessment, the user selected Option B: a Rust-only `fava-relay-server` crate over `fava2`'s
  shared primitives and `fava-event-store`, targeting personal/custom programmable relays plus
  dogfooding in `fava2`'s tests and REPL (replacing `nostr-rs-relay`), covering NIP-01, NIP-11,
  server-side NIP-42 `AUTH`, and write/read policy hooks.

> the fire and forget is fine; it's a small cornerstore -- there are no guarantees in life. that's fine that the relay answers with OK true meaning I accepted this event... whether its persisted or not.. its fine if its not fully guaranteed. Yes, perhaps adding a flush() would be useful for shutdown though.

> let's just delete them -- we can revisit how to make the restoration of older versions work, but that's very much YAGNI compared to all this stuff youre pointing to

> yeah, a reading error can return a result; sounds better for clients too, right?

2026-12-03, current session (exact UTC time unavailable). Clients and relays share one storage
boundary (`fava-event-store`) with fire-and-forget writes plus `flush()`, hard-deleted replaced
rows (dropping `EventCache::versions`, with lightweight in-memory V1 rollback inside
`fava-events`), and `Result` on storage reads and one-shot queries while live subscriptions remain
infallible.

> 3. I would rather not hand roll http support; I would rather have a new depedency instead

> 4. I would prefer to not have to allow/reject any filter -- if there's no reason to have that validation of whether the filter received something known or not, then just dont validate it. If there's something beyond too-eager, validate-things-just-in-case, then I'm ok if for now we can't support unknwon filters. But we'd need to revisit that because supporting unknown filters would be good.

2026-12-05, current session (exact UTC time unavailable). `fava-relay-server` uses a real HTTP
server dependency rather than hand-rolling HTTP parsing, and `fava-primitives` ignores unknown
non-`#` filter keys during wire deserialization (revisiting unknown filter support later).
Answered by A12 and [Product](product.md) A12.

## Assumptions

- A20. **Parsed SQLite boundary (2026-10-23 approved adapter design).** fava-event-store-sqlite
  owns physical event/tag encoding, indexed SQL matching, separate event–relay rows, additive
  persistence and transactions ([fava-event-store](event-store.md) A43). fava-event-store owns
  pending visibility and ephemeral exclusion. fava-events supplies resolved coordinate/deletion
  decisions; observations and producers require no storage-specific handling. Public cache
  interfaces and their failure behavior remain unchanged.

- A19. **Incremental observation boundary (2026-10-22 agent design).** fava-events projects
  coherent events and relay URLs for admission, excluding relay timestamps from both query and
  change output. fava-observations owns membership and per-item added/updated events or removed
  IDs. fava forwards the creation-time callback without collecting events. Consumers retain and
  order events only when their task needs it. The callback API and finite matching computation
  cache are specified in [fava-observations](observations.md) A15–A16.

- A18. **Backfill-only observation limits (2026-10-21 user correction; implemented; limits applied
  by the cache since 2026-10-28).**
  The event cache applies each supplied limit to the stored backfill it returns (500 when a
  filter has none), with relay admission and expiry, and fava-observations accepts later matching
  arrivals beyond that count. The consumer never applies the limit
  ([fava-event-store](event-store.md) A49). Refiltering preserves still-matching held events rather
  than capping them to a new backfill limit ([fava-observations](observations.md) A13–A14). No owner turns EOSE into an event
  delivery barrier, and deletion does not request a replacement to refill the backfill count.

- A17. **Event-only observation output (2026-10-21 user correction; implemented).**
  The cache owns event–relay associations. fava-observations uses them for admission and publishes
  relevant event changes. New relay associations that preserve membership and events
  produce no observation output. Event-change/query carriers are described in
  [fava-observations](observations.md) A12. A separate relay-information API remains undecided.
  Observations hold event IDs; resolved replacement, deletion and expiry reach holders by ID
  independently of cache retention.

- A16. **Scoped event query correction (2026-10-20, replaced 2026-10-23 by events A48), implemented.**
  fava installs the cache in fava-events; `FavaEvents::query` is the cache's query, projected to
  timestamp-free events with expired ones left out. The cache owns version selection, deletion,
  ordering, limits, relay admission, expiry and additive storage merging; fava-events does not re-check its answer, does
  not read fava-publications, and submits arrival contributions without stored-history premerge.
  Scope admission and live state remain with fava-observations. Unfinished publications are
  ordinary cache contents ([fava-events](events.md) A48). This replaces A14's backfill-only
  result split.

- A15. **Ingestion boundaries (2026-10-20), worker/metadata implemented 2026-10-21.** fava-events owns Nostr
  interpretation on its worker (fava-events A40); the cache owns additive same-ID storage merging,
  associations and indexed pending visibility (fava-event-store A39–A40). fava-events sends ordinary
  event/association updates without reading prior existence or relays. Targeted rank/deletion
  metadata replaces broad `EventFacts`. fava-observations owns direct held updates and coalescing;
  it applies fava-events-resolved effects to held event IDs. fava-event-store-sqlite owns physical transactions and its parsed representation (A20). This
  updates A14's merge/inline mechanism; fava remains callback assembly with no forwarding worker.

- A14. **Event-flow boundaries (2026-10-17), merge/input mechanism replaced by A15.** The required logical cache owns matching stored
  reads and visibility regardless of physical write timing. fava-events merges records and owns
  replacement/deletion/expiry facts, with named support lookup rather than another filter
  engine. fava-observations owns views, affected-reader membership, final selection and delivery, and
  requests fava-subscriptions-owned relay demand. fava injects synchronous callbacks and assembles
  owners. This settles A9/A13 for this event-flow path; relay-builder composition remains A12.

- A1. This file gathers the boundary rules that cut across areas. Area specs own behavior; this file links.
- A2. The rule carried from NMP to fava2 is the principle, not the mechanism: fava2 has no kernel,
  Swift/Kotlin layer or Chirp app, so statements about those are applied to their fava2 counterparts
  (the app to an example app, the kernel to the core crates, a NIP crate to a protocol crate).
- A3. A crate's owner statement is the first paragraph of its README, kept short. The owner map in
  Design comes from those READMEs and the crates' `Cargo.toml` and source; the user has not
  approved it. Open: the user asked for a compile-true "what does each crate own" report
  (2026-06-30, NMP); none exists in fava2.
- A4. A change belongs in the crate that owns the state it mutates or the protocol it speaks.
- A5. "Validate strictly what is necessary" is applied as: a crate checks its own protocol's
  meaning; signatures are checked once, at ingest, by the events owner. It adds no other checks
  and no limit of its own. The user said "rather under validate than over validate. Always"
  (2026-09-02) and allowed a limit "if there is some limitation we add because it makes something in
  the design way easier" (2026-09-03).
- A6. File and crate size are not a rule (see Changes of direction). An oversized file is read as a
  possible sign of two responsibilities and checked for that, not split by count.
- A7. "Master vs rulings" in Design is an agent audit of `master`. Each item names the file, the
  line and the rule. An item is a violation only where the rule is the user's own words; where the
  location of code was the agent's choice, the item says so. None of it is scheduled work.
- A8. **Resolved (2026-10-27 / 2026-11-09 / 2026-12-05).** Reply, repost, and semantic tagging
  builders do not live in `fava-publications`. On 2026-10-27 the user asked to "add support on
  event builder to tag events and pubkeys", placing event/pubkey tagging and `reply` in
  `fava-event-builder`; on 2026-12-05 `EventBuilder::repost` and the NIP-10/NIP-22 thread helpers
  (`ThreadTarget`, `thread_root`, `thread_parent`, `reply_filter`) joined them there
  ([event-builder](event-builder.md) A8, A27–A29). The group's `h` preparation is settled by the
  2026-11-09 `fava-simple-groups` publish operation ([Protocols](protocols.md) A13–A15); no
  `TagValue` extension is required.
- A9. Open: whether `fava-subscriptions` may keep its own reduction of accepted events and
  retained publications, including its own replaceable-winner and deletion rules, or whether that
  reduction belongs beside the event store's. The user agreed to one event level (2026-09-19, see
  [fava-subscriptions](subscriptions.md)) and said "not carrying two sources of truth for one fact"
  (2026-08-30); the ledger does not say where the one rule lives. On 2026-10-06 the user
  ruled out generic replacement checks in fava-router-outbox, a consumer, and asked to keep the generic
  rule's owner question tracked while focusing the subscription/outbox correction.
- A10. Fixed caps in crates (for example 4,096 recent ids) are not counted
  as violations. The user called invented limits "made up" and prefers none, and accepted those
  needed by the language or the design (2026-08-26); each cap is undecided.
- A11. Publication intent owns its lifecycle, destinations and answers. `fava-event-builder` owns
  event finalization and calls the canonical id calculation owned by `fava-primitives`;
  the signer owns its own waiting. fava-publications
  does not re-finalize payloads or re-check those owners' outputs. Verification of external input
  remains with its ingest owner; the exact local/signer source trust boundary is open in
  [fava-signer](signer.md) A6 and [fava-publications](publications.md) A8.
- A12. **Resolved (2026-12-03, 2026-12-05, updated 2026-12-13).** Shared primitives compose directly for both clients
  and relays with one owner per concern: `fava-primitives` owns bidirectional NIP-01 wire framing,
  `FilterSnapshot` deserialization (ignoring unknown non-`#` keys), and `FilterIndex`;
  `fava-event-model` owns single-owner Nostr event verification and lifecycle rules;
  `fava-event-store` (`fava-event-store-sqlite`, `fava-event-store-memory`, or custom backends) is
  the single shared storage boundary (hard-deleting replaced rows, returning `Result` on reads, and
  exposing `flush()`). `fava-relay-server` is a Rust-only serving crate over `fava-event-store`
  owning incoming HTTP (NIP-11) + WebSocket NIP-01 sessions, standalone `bind`/`serve` and embeddable
  `RelayEndpoint` (exposing only `http::Request<B>` / `http::Response<bytes::Bytes>`, never
  `hyper::body::Incoming` or `http_body_util`), slow-peer isolation, server-side NIP-42 `AUTH`,
  and an additive composable `RelayPolicy` stack (`RelayServerBuilder::policy`, `store()`,
  `StoredEffects`, `CommittedEffects`, `.on_commit(...)`), with zero dependencies on client-only
  crates (`fava`, `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`,
  `fava-observations`, `fava-signer`) or `rusqlite`. `fava` remains the client-only assembly facade
  ([fava](fava.md) A14).
- A13. Open: how the subscription input represents events from different places without a
  publication-specific event category, following the 2026-10-07 correction. The common input
  contract and affected owner boundaries remain to be designed.

## Design

### The owner map

Each crate owns one thing and knows no more than its dependencies say. This is what `master`
builds; behavior is in the linked specs. The column lists non-test uses; item 3 lists manifest
entries used only in tests.

| Crate | Owns | Depends on (fava crates the non-test code uses) | Must not know |
| --- | --- | --- | --- |
| `fava-live` | `Value`, `Live`, derived values ([fava-live](live-values.md)) | none | any Nostr type |
| `fava-primitives` | Nostr's values: `Event`, ids and their calculation, keys, signatures, kinds, tags, filters and their matching, relay URLs, and `Decrypted` (an event with its plaintext) ([fava-primitives](primitives.md)) | none | I/O, policy, private keys, signing |
| `fava-event-builder` | `EventBuilder`, its DSL, JSON drafts, semantic tagging (`reply`, `repost`), NIP-10/NIP-22 thread helpers, content pending encryption and the `Encryptor` trait, and finalization ([fava-event-builder](event-builder.md)) | `fava-nip19`, `fava-primitives` | signing, any cipher, routing, publishing |
| `fava-nip19` | every NIP-19 human-facing encoding ([fava-nip19](nip19.md)) | `fava-primitives` | fetching, routing, signing |
| `fava-nip49` | password encryption and decryption of raw 32-byte private keys as `ncryptsec` ([fava-nip49](nip49.md)) | none | signers, key validity, storage |
| `fava-nip51` | list items of any kind: public tags, encrypted content, their edits and reads ([fava-nip51](nip51.md)) | `fava-primitives`, `fava-event-builder` | any list kind or row meaning, decrypting, encrypting, querying, signing, publishing |
| `fava-encryption-store` | the `EncryptionStore` trait: decrypted payloads by reader, peer and ciphertext ([fava](fava.md) A51) | `fava-primitives` | signers, which NIP, how a store is opened |
| `fava-encryption-store-fs` | decrypted payloads as `<hash>.raw` files in one directory | `fava-encryption-store`, `fava-primitives` | signers, decryption |
| `fava-event-model` | `EventWithRelays`, `EventChange` and the shared `DeletionTarget` values | `fava-primitives` | storage, relays, deletion request interpretation |
| `fava-event-store` | logical cache visibility, the in-memory current intended-relay projection, and the physical storage contract | `fava-event-model` | `fava-relay` and `fava-relay-pools`, `fava-observations` |
| `fava-event-store-sqlite` | SQLite implementation of that contract | `fava-event-store`, `fava-event-model` | `fava-events`, `fava-relay` and `fava-relay-pools` |
| `fava-event-store-memory` | one configurable memory LRU and associated retained facts | `fava-event-model`, `fava-event-store` | `fava-relay` and `fava-relay-pools`, `fava-observations` |
| `fava-events` | Nostr replacement/deletion/expiry interpretation on its processing worker ([fava-events](events.md)) | `fava-event-model`, `fava-event-store` | reader membership, relay work, input validation |
| `fava-observations` | membership, affected-reader matching, event-change delivery and the fold of an observation to values, `mapped` ([fava-observations](observations.md)) | `fava-event-model`, `fava-events`, `fava-live` | physical storage, signing, wire frames |
| `fava-signer` | the `Signer` trait, its `Encryption` parts, which NIP reads a text and who the peer of an event's content is, and signer and encryption errors ([fava-signer](signer.md)) | `fava-primitives`, `fava-event-builder` | a registry of signers, a current account, availability, storage of private keys or decrypted payloads, login policy |
| `fava-signer-local` | one local private key as a `Signer`: key generation, BIP-340 signing, NIP-04 and NIP-44 encryption | `fava-signer`, `fava-primitives`, `fava-nip19` | account selection |
| `fava-relay` | one relay: connection, REQ/send, NIP-11, AUTH on it, the frames ([fava-relay and fava-relay-pools](relays.md), [Authentication](authentication.md)) | `fava-events`, `fava-live` | `fava-routing`, `fava-publications`, the WebSocket |
| `fava-transport-websocket` | the production socket and NIP-11 fetch | `fava-relay` | when to connect or what to write |
| `fava-relay-pools` | one `Relay` per URL ([Authentication](authentication.md) A11) | `fava-relay` | a relay's transport or protocol |
| `fava-relay-server` | Rust-only incoming HTTP (NIP-11) + WebSocket NIP-01 relay sessions, standalone `bind`/`serve` and embeddable `RelayEndpoint` (using only `http::Request<B>` / `http::Response<bytes::Bytes>`, no `hyper::body::Incoming` or `http_body_util` in its public API), slow-peer isolation, server-side NIP-42 `AUTH`, and additive composable `RelayPolicy` stacking (`RelayServerBuilder::policy`, `store()`, `StoredEffects`, `CommittedEffects`, `on_commit`, `supported_nips`) (A12) | `fava-primitives`, `fava-event-model`, `fava-event-store` | `fava`, `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-observations`, `fava-signer`, `rusqlite`, NIP-29, client accounts |
| `fava-relay-nip29` | Rust-only composable, mixed-relay-friendly NIP-29 group `RelayPolicy` plug-in over `fava-relay-server` (wired via `RelayServerBuilder::policy`, `require_group_events` defaulting to `false` with scoped kind `5` deletion checks): group lifecycle (`9000`–`9022`), relay-signed `39000`–`39005` state events, access flags (`private`/`restricted`/`hidden`/`closed`), `supported_kinds`, `previous` tags, and custom role/action authorization | `fava-relay-server`, `fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-event-builder`, `fava-signer` | `fava`, `fava-simple-groups`, `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-observations`, `fava-signer-local`, `fava-event-store-memory`, `rusqlite`, `uniffi` |
| `fava-routing` | the routing engine and `Route` ([fava-routing](routing.md)) | `fava-live` | any router, fava-subscriptions, fava-publications |
| `fava-router-app`, `fava-router-fallback` | fixed relay sets | `fava-routing` | discovery |
| `fava-router-hints` | provided relay hints and referenced cached event provenance | `fava-event-store`, `fava-event-model`, `fava-routing` | relay connections, pending publications |
| `fava-router-outbox` | NIP-65 relay lists | `fava`, `fava-live`, `fava-routing` | relay connections |
| `fava-scope` | `Scope` (the resolved operation context, never built by apps), `Session` ([fava-scope](scope.md)) | `fava-primitives`, `fava-signer` | any owner |
| `fava-publications` | durable publication intent, signing by the author's signer, destinations ([fava-publications](publications.md)) | `fava-signer`, `fava-events`, `fava-event-model`, `fava-relay`, `fava-relay-pools`, `fava-routing`, `fava-scope` | how a protocol builds its events (see below) |
| `fava-publications-store-json` | per-publication JSON files and terminal-file deletion | `fava-publications`, `fava-relay` | publication transitions, signer availability, `fava-routing` |
| `fava-subscriptions` | routes and per-relay demand/progress; recent relay checks, designed and not implemented ([fava-subscriptions](subscriptions.md) A38–A43) | `fava-live`, `fava-relay`, `fava-routing`, `fava-scope` | event records, matching, signing; it reads the scope's relay settings and account, never its signer |
| `fava` | assembly, delegation, the app's live `Filter` and `Values`, and nested queries (`LiveQuery`, `ValueSubscription`, started once per operation under the operation's settings), and decrypting through the encryption store ([fava](fava.md) A31, A32, A50) | `fava-signer`, `fava-encryption-store`, `fava-event-builder`, `fava-events`, `fava-event-store`, `fava-publications`, `fava-relay`, `fava-relay-pools`, `fava-routing`, `fava-scope`, `fava-subscriptions`, `fava-transport-websocket` | any protocol, any domain state |
| `fava-feed` | the merged, ordered list of several sources' events, and the older pages that extend it ([fava-feed](feed.md)) | `fava`, `fava-live`, `fava-primitives` | opening any read path of its own (every read is `Scoped::subscribe`), relay choice beyond pinning a page to a relay a source already asks, sorting other than by time, rendering and virtualization, repost targets |
| `fava-follows` | NIP-02 keys, list edits and query DSL ([Protocols](protocols.md)) | `fava`, `fava-event-builder`, `fava-nip51`, `fava-primitives` | verification, storage, relay connections, signing and publication mechanics |
| `fava-napplets` | NIP-5D manifest kinds (`5129`, `15129`, `35129`), typed references, manifest decoding, capability checks, and live queries ([fava-napplets](napplets.md)) | `fava`, `fava-primitives` | verification, storage, relay connections, replacement, deletion, Blossom downloads, host sandboxing, and NAP brokering |
| `fava-simple-groups` | NIP-29 kinds, rows, group relay selection, drafts and query DSL ([Protocols](protocols.md)) | `fava`, `fava-live`, `fava-event-builder`, `fava-nip51`, `fava-primitives` | verification, event history, storage, relay connections, replacement, signing and publication mechanics or lifetime |

`fava-follows` owns kind 3. `fava-napplets` owns kinds 5129, 15129 and 35129. `fava-simple-groups` owns kinds 39000 to 39005, the 9000-range group
management events and kind 10009; its restored operations are in [Protocols](protocols.md),
including live group metadata composed from native query ordering and a live-value projection
(A17 there). `fava-router-outbox` owns kind 10002.
`fava-event-builder` builds kind 6 and kind 16 reposts (NIP-18,
[event-builder](event-builder.md) A27) and kind 1111 comments (NIP-22 replies,
[event-builder](event-builder.md) A14) and names those kinds through `KIND_REPOST`,
`KIND_GENERIC_REPOST`, and `KIND_COMMENT` in `fava-primitives`, the same way `fava-router-outbox`
uses `KIND_RELAY_LIST`. No other crate names those kinds.

### Direction of knowledge

The implementation splits additive storage merging from Nostr interpretation: the cache merges same-ID
signatures and event–relay associations; fava-events chooses coordinate winners and deletion/expiry
effects. fava-publications supplies current intentions; their temporary projection belongs to
the shared logical cache and never becomes confirmed relay provenance. fava-observations
receives confirmed and current intended relay URLs for admission and delivers event additions/updates
and removed IDs; relay provenance has a separate, not-yet-selected API (A17/A19). The worker belongs to
fava-events, pending visibility to the cache, and view-oriented coalescing to fava-observations.
Observation limits bound stored backfills; matching live arrivals grow the view past them (A18).
fava connects them. The owner map's dependency inventory describes
current Rust; the parsed SQLite representation stays within the adapter (A20).

- `fava-live` and `fava-primitives` depend on no other fava crate; `fava-event-model` depends
  only on `fava-primitives`, and `fava-signer` on `fava-primitives` and `fava-event-builder`; `fava-scope` depends only on `fava-primitives` and `fava-signer`.
- Owners do not import each other except where the table says so. `fava` is the only crate that
  connects them.
- `fava` does not import protocol crates or fava-router-outbox. fava-router-hints receives the existing fava-event-store provider and reads cached
  provenance once at route open, as clarified on 2026-10-09 ([fava-routing](routing.md) A12). It adds
  no new owner or special facade lookup interface.
- A read and a write reach a relay only through `fava-relay`; besides it, only the transport
  adapter handles wire frames ([fava-relay and fava-relay-pools](relays.md)).
- `fava-relay-server` depends only on `fava-primitives`, `fava-event-model`, and `fava-event-store`
  (never on `fava`, client-only crates, `fava-signer`, NIP-29, or a specific storage backend), and
  neither `fava` nor any client crate depends on `fava-relay-server` (A12). `fava-relay-nip29`
  composes over `fava-relay-server`, `fava-primitives`, `fava-event-model`, `fava-event-store`,
  `fava-event-builder`, and `fava-signer`, with zero client crate dependencies in `[dependencies]`
  and zero `rusqlite` or `uniffi` coupling.
- Id and signature checks of relay-shown events belong to `fava-events` alone, once per unseen
  event, through its private `verify_event(event, source)` ([fava-events](events.md) A52).
  `fava-relay` does not check; a locally built event is not rechecked.

### Master vs rulings

Each item was found by reading `master`; A7 says how to read the list. Items 1 and 2 are
confirmed duplication whose owner is still open (A9, A8); items 3 and 4 are candidates whose
ruling is open.

1. **Historical finding, replaced by A14's event-flow owner split.** The previous audit found
   two implementations of the replaceable-winner rule and deletion rule:
   `crates/event-store/sqlite/src/lib.rs:49` (the `winners` table), `:316-346` (replacement)
   and `:355-395` (deletion) rank a replaceable event by `created_at` and id;
   `crates/fava-subscriptions/src/level.rs` (`EventRank`, `LevelIndex`, `coordinate_members`,
   `coordinate_winners`, the deletion index and `is_deleted`) do the same over accepted events and publications. `fava-event-model` owns
   `deletes` (`crates/fava-event-model/src/lib.rs:107`), which subscriptions uses. Rule: one owner
   per fact (2026-08-30). Owner open: A9.
2. **Resolved: `fava-publications` no longer builds other protocols' events.** Event/pubkey
   tagging and `reply` moved to `fava-event-builder` on 2026-10-27 (after deletion of
   `fava-publications`' construction module in `c11cde96`), group `h` preparation moved to
   `fava-simple-groups` on 2026-11-09, and `EventBuilder::repost` landed in `fava-event-builder`
   on 2026-12-05 (A8). `fava-publications` owns publication intent and delivery only.
3. **Manifests name dependencies the crates use only in tests, or not at all.** Used only under
   `#[cfg(test)]` in `src`: `fava-events` in `fava-relay-pools` (`Cargo.toml:10`; use at
   `src/lib.rs:86`) and `fava-live` in `fava-publications` (`Cargo.toml:13`; use at
   `src/lib.rs:2429-2430`). Named in no file of the crate: `fava-events` in `fava-routing`
   (`Cargo.toml:13`), `fava-live` in `fava-router-app` and `fava-router-fallback` (`Cargo.toml:9`
   each); `fava-live` in `fava` (`Cargo.toml:13`) is used only by `crates/fava/tests/`.
4. **AUTH and the NIP-11 fetch belong in `fava-relay`.** `crates/fava-relay/src/relay.rs` holds
   the shared state, the connection loop, filter coverage, sends and the NIP-11 fetch
   (`fetch_document`); no AUTH code exists there, since NIP-42 is not built. The split the user
   asked for on 2026-08-19, networking apart from subscription aggregation and execution, exists:
   the socket is in `fava-transport-websocket`. What remains open is AUTH. On 2026-09-01 the user
   described an authentication owner that listens for connection-state changes and asks the app's
   policy; [Authentication](authentication.md) records that AUTH sits inside the relay (A19) and
   the connection rule the user set on 2026-11-02 (A11 to A13). This is an Authentication question, not a
   finding.

Checked and found clean, each search paired with one that hits: no relay URL or pubkey is
hardcoded in `crates/*/src` outside tests (`wss?://` matches only the scheme rewrite in
`fava-transport-websocket/src/lib.rs:202-203`); nothing polls (`sleep` and `interval` match only
the reconnect backoff at `fava-relay/src/relay/connection.rs:341`, and the reply and flush
deadlines at `:415` and `:418`; the other
`sleep` hits are inside test modules). NIP-19 Bech32 codecs belong to `fava-nip19`. The AUTH
kind 22242 belongs to `fava-relay` (`context.rs:47`). NIP-09 request interpretation belongs
to `fava-events` ([fava-events](events.md) A60).

Not counted: `Fava` keeps the shared defaults (`crates/fava/src/lib.rs:41`, `:97-119`) although its README
says it "holds no domain state". Whether defaults are domain state is [fava-scope](scope.md)'s question.
