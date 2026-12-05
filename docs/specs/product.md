# Product

What fava2 is for, and the rules that hold across every area. How an app assembles it is in
[fava](fava.md); each owner's behavior is in its own spec: [fava-live](live-values.md),
[fava-signer](signer.md), [Authentication](authentication.md), [fava-relay and fava-relay-pools](relays.md),
[fava-event-store](event-store.md), [fava-events](events.md), [fava-subscriptions](subscriptions.md),
[fava-publications](publications.md), [fava-routing](routing.md), [fava-scope](scope.md) and
[Protocols](protocols.md). How it is proved is in [E2E apps](e2e-apps.md) and
[Verification](verification.md). How agents work with the user is in [Miscellaneous](misc.md).

## Requested

### Before fava2: NMP and Fava

fava2 replaces the user's earlier Nostr libraries, NMP and Fava. The directions below were given
while working on those; they are quoted here because they are directions about this product, not
about code fava2 has. Directions about predecessor code fava2 does not have (NMP's native
Swift/Kotlin packaging, UI components, its store engine) are not quoted.

> … Exceptions are almost always bad design coupling with things that shouldn't have any concern with other modules. I.e. a rule that we make an exception because .... reasons.
>
> So, what is this "NMPEngine.groupMessageIntent" ? because that sounds a lot like nip29 wording/concerns are leaking out of the nip29 crate; which would be a travesty

2026-07-26 01:20, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`. An agent had used the
word "exception" about NMP.

> and even broader; let's send a bunch (5? 10? 20?) subagents to review all corners of nmp to ensure that we are sticking to proper engineering, proper SRP, DRY, that we understand properly and respect the responsibiltiies of the different modules and avoid leaking concerns and gluing together module that shouldn't be.
>
> (even if something was "accepted" because someone wrote a document saying that it was ok to make a hack; that's not "accepted")

2026-07-26 01:22, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`

> … just because an app says that it wanted to use it or that its using it don't allow bending the soundeness of the architecture; there are ZERO backwards compat concerns.
>
> The only concern is utter architectural soundeness and cleanliness.

2026-07-26 01:23, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`. An agent had proposed a
framework for auditing NMP.

> review profoudnly and guard. If something becomes readily apparent that bad design leaked in, fix it properly and completely.

2026-07-26 01:58, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`, as a `/goal` objective
(repeated as the same objective until 06:57).

> you shouldn't design about what mosaico does!

2026-07-28 15:33, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`

> you should prioritize around what's RIGHT for all apps; not a fucking SINGLE app, are you insane?

2026-07-28 15:33, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. The library serves
every app; no single app's needs set its design.

> … there should be no "repo jargon" solidyfing a wrong term. …

2026-07-28 15:40, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`

> … this is not particular to nip29 in anyway and should be resolved by nmp but not in a way that nip29 is concerned about; it's the same for everything

2026-07-28 15:47, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, about letting apps
describe an event roughly and having the library fill in pubkey, `created_at` and id
([fava-publications](publications.md)). *Adjacent* (publications, protocols): a need that every event
has is solved once, generally, and no protocol crate is involved in it.

> no backwards compatibility!!!! I told you this so many times!!! …

2026-07-28 16:08, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`

> … 2. B. But .explicit shouldn't be an npub... npub (any bech32) is outward-facing decoration; internally it should be a pubkey. Nothing internal should use bech32 encoding, bech32 encodings are to show something to the user or to receive something from a user
> …
> 4. that OBVIOUSLY belongs in the nmp-nip29 crate! nmp doesn't know about ANY of this, but the nip29 crate does!

2026-07-28 20:16, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, answering items
1–4 of an agent's questions. *Adjacent* (protocols): the
core knows no protocol; the protocol crate does.

> … if a developer wants to shoot themselves on the foot we need to let them do that, we can provide guardrails, but at a certain point we'd be introducing more harm by adding restrictions than not.
>
> Yes, of course I didn't mean that nip17 should introduce a separate querying approach, parallel to the existing querying system! I meant that any routing crate should use the querying system to retrieve the data they need! …

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, after an agent
warned "no linked crate → no DMs"; the user took it to mean an app could hand-roll gift wraps. *Adjacent* (routing, protocols): a crate that
needs data uses the same querying an app uses.

> … 4. "aren't deleted yet" --- if you understood the allergy, how my skin crawls, when I see you defaulting to NOT removing DIRTY code for STUPID backwards compabibility reasons to maintain backwards compatibility with something that literally has no external users.... it just enrages me so much.... …

2026-07-28 21:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`

> … conventions should have a doc that expands on them AND a quick pointer in claude.md and agents.md; backwards compatibility should mention no external consumers and that clean architecture is the absolute priority.

2026-07-28 22:43, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Answering an
agent's proposal to file issues; the message itself says "file both".

> no, a test to explicit ensure we are not able to read an old journal row is still a way of backwards compatibility, it's asserting not supporting an old approach, which is still encoding awareness of some old approach. Positive or negative awareness are both awareness. We should simply delete "legacy" bullshit.
> …
> let's just make sure we are not using bech32 encoding to internally pass data around and that bech32 remains a concern of displaying something to the user or resolving entities that come from the user. …

2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, answering an
agent's proposed rules, one of which was a test that old journal rows are unreadable.

> do you understand that there's no 3rd party consumers of ANY of this?!?? there is no need to preserve any old schema! no table names, nothing!

2026-07-28 22:58, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`

> fuck 'em -- kill that legacy_secret shit too

2026-07-28 23:01, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, about NMP's
compatibility names.

> and the _v1 suffixes too

2026-07-28 23:01, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, the next message.
Version suffixes go with the other compatibility names.

> … let's not go too into YAGNI territory; let's produce a properly architected, properly scoped, reusable/composable set of primitives. …

2026-08-12 09:53, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`

> … NIP-51, as it stands, is a dumping ground of completely unrealted concepts (mute list,
> followsets, bookmarks, pinned events) and all they have in common is that the semantics are the
> same.
>
> ALL those examples should be independent crates, whenever we want to support them, that provide
> that functionality like nmp-bookmarks, nmp-followset, nmp-mutes, etc, etc

2026-08-12 10:20, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. *Adjacent* (protocols): a
NIP document's number does not make a crate; each concept is its own crate (A5).

> … 4. I wish we wouldn't leak terms line nip65 into app-facing code, can't we call it like NMPConfig(routing = outbox(indexerRelays)) or something like that?
> …
> 8. `NMPGrouPredicate` sounds very technical -- what's a predicate? we need a better name that sounds more human. …

2026-08-12 11:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, reading an agent's app
guides. The user added that some items were questions, not directions. The example spelling is
an example.

> … 7. this is wrong; al that sounds just like an array with extra steps. The distinct meaning of what the relay array means is given by the context (nmp.groups(on: ...) vs nmp.publish(to: ...)) -- in the same way that a calculator doesn't need a Calculator::NumbersToMultiply and Calculator::NumbersToDivide -- they are just a bunch of numbers, the difference is whether you're doing `x * y` or `x / y`.
>    Refusing emptiness, canonicalizing & deduping should belong in lower layers (i.e. it doesn't make sense to canonicalize and dedup both at the nmp.groups() and at the nmp.publish() and everywhere else that takes an array of relays; it belongs in a lower level primitive where REQing and EVENTing converge). …

2026-08-12 15:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, about an agent's proposed
wrapper type for a list of relays. *Adjacent* (relays, scope): relay lists are plain values, and
one lower layer normalizes them.

> … I want to ensure we are not making this more complex than it needs to be and that we don't violate YAGNI too much, agian, not saying we are violating it, but let's ensure that the types, states and all that earn their keep. …

2026-08-12 19:33, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`

> oh, no, you'r saying that nmp would need to depend on ALL crates that provide this replaceable event functionality??? nah, that's not gonna fly -- obviosuly! that's the opposite of the design we want!

2026-08-13 06:24, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. The core does not depend
on protocol crates.

> what about feature flags? I hate when sometimes agents add something I request behind a feature flag (I don't mean rust  features concept, I literally mean stuff like "enable_bla_bla=1"

2026-08-13 09:23, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`, asked of Mosaico's
development rules. An agent agreed a no-feature-flags rule should be explicit; the user answered
"ok, add it" (09:27, same session).

> I want you to keep in mind $cohesive and $simplify guidelines; complexity and indirections should really earn its keep -- we should lean towards not violating YAGNI rather than too early acceptance of adapters and complex abstractions "just in case". While retaining a sound architecture.

2026-08-13 20:33, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`

> your Gist about the refactor is totally focused on LOC reduction; that's more like a vanity metric, LOC going down is a sign of progress, but it's not the real interesting part -- what we want is simplification of the codebase, improvement of architecture, SRP improvements, reduction of coupling and any of those proper architecture engineering stuff.
>
> not just LOC comparisons.
>
> keep the main thing the main thing!

2026-08-14 07:36, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`

> but stuff like the nip29 groups -- if the primitives have been built properly anf the nip02 stuff is already done, that stuff should literally be a couple of lines of code, right? that should be absolutely trivial

2026-08-14 17:30, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. *Adjacent*
(protocols): well-built primitives make a protocol crate small.

> … THiS IS FUCKING STUPID! THIS DOES NOT EXIST,  IF A CALLBACK BLOCKS FOREVER THE DEV SHOULD FUCKING FIX THE CALLBACK NOT ADD SOME FUCKING INSAME MACHINERY TO PROTECT SOMETHING RETARDED!!!!

2026-08-15 07:02, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`, about an agent's
requirement that the engine survive a callback that blocks forever.

> " For NIP-02 t" and for anything! there MUST NOT BE ANY FUCKING STUPID PROTECTION, IF THERE'RE BUGS ON THE CALLBACK OR WHATEVER LET IT EXPLODE!

2026-08-15 07:02, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`, correcting the agent,
which had narrowed the previous message to NIP-02.

> there has been a lot of activity (read the mosaico channels for nmp and last 24 hours of PRs) that has zeroed-in on reducing LOC obsessively, as if that were the main goal; it's not, reducing LOC is important, but it should be a side-effect of rearchitecting nmp better, not as a goal onto itself …

2026-08-15 10:01, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`

> … I think a proper API makes sense, but just because it lacks the proper API doesn't mean it shouldn't split -- it literally means the opposite: the fact that a proper API making crates usable outside of it is precisely what we want to be able to have a proper build system.
> …
> my instinct, as a non-rust developer, make the non-split-crates sound like a bunch of spagetti code with no clear responsibilities and boundaries.
>
> Again, I have no idea

2026-08-15 10:17, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`, about splitting a large
crate that lacked a public API. The user marked it as instinct, not a ruling.

> … we don't need to oversplit into a million crates out of dogma, we just want to find the right balance in between one core crate that does 20 different things and 20000 crates where most of them are just faking bullshit middle-manager shit

2026-08-15 10:33, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`

> yeah, file as an issue, we should still keep things correct even if they have no bad side effects, so that unwanted recompute should be fixed at some point

2026-08-15 14:21, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. An agent had found a
recompute on account change with no visible effect.

> I don't care if its not "new" -- there's a ton of complete bullshit hallucinated garbage in this repo

2026-08-15 18:37, Pi session `01a00660-0c60-77b6-a519-b6a1ebea121f`, answering an agent that
defended code because it was not new.

> what I'm saying is that these massive things are doing a million responsibilities, mutating state all over the place, massively coupled, with all imperative programming everywhere, and breaking these into clearly defined interfaces with clear boundaries will highlight horrible unnecessary coupling, state ownership and all shit like that; it's not a matter of removing dependencies, it's a matter of clearly stating what owns state, what mutates it, where pure functions can live, and all shit like that

2026-08-16 12:25, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`

> just because something is a workspace member doesn't mean it's actually useful

2026-08-17 08:35, Pi session `01a00ed0-cb21-7996-ac3f-289c9517d8bd`

> … "one door out of eleven"??? that worries me more than anything -- why are there "eleven doors" doing the same thing? …

2026-08-17 10:08, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`

> all this mutations-happen-everywhere is part of why I've been pushing and pushing you to break these huge crates into way smaller pieces that follow SRP …

2026-08-17 10:36, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`

> 7 write doors? yes obviosuly that's bad …

2026-08-17 10:49, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> poller? wait so your proposal includes polling?

2026-08-17 15:07, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> I hope you are not saygin that because something exists in some fucking current shape then that's the right fucking design because I'll kill myself

2026-08-17 15:30, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> I DONT GIVE TWO FUCKS IF IT ALREADY FUCKING EXISTS I WANT TO MAKE IT FUCKING BE RIGHT!!!!

2026-08-17 15:31, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> … definitely "two doors" sounds like a horrible thing we need to fix …

2026-08-17 16:35, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`

> … 4. that's your job to propose to me; all I can tell you is that I hate the idea of the engine growing and growing in responsibilities and that every single time we moved responsibilities into separate modules or crates, bugs have become immediately obvious …

2026-08-17 16:38, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, answering an agent's
list of open publishing decisions.

> let me be clear; I will push very hard against a "just fucking keep it in nmp-engine" -- if that's the call there better be a good defense on how it will have a very bounded way of not getting state and responsiobilities intermigneld all over

2026-08-17 17:12, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> … not with "whatever already exists", it's ok to shift things, what we want is that the north star we aim for for it to be internally consistent and sensible and to provide good DX. …

2026-08-17 21:19, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`

> … important to not take ANYTHING as "this must exist" or allow getting fooled by hallucinated docs that say that certain feature must exist or something like that; we want to simplify simplify simplify

2026-08-18 14:23, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`

> nothing is "sanctioned" -- every bullshit that is sanctioned is some hallucinating agent taking the easy way out

2026-08-18 18:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`

> no, the offline-first part *is* needed, stuff like that *is* important, what we dont need to obsess over is this "faulty disk protection" and shit like that

2026-08-18 20:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, right after telling
an agent that restoring from the database after a failure is not important. *Adjacent*
(publications, event-store): offline-first is required; protection against a failing disk is not.

> … I only want to be asked for features that we want to support, and I want about the minimal design that would cleanly get us there, and before adding a bunch of crap like all these "fail safety" bullshit, I want to be asked whether it's worth it or not (with enough context to actually make the call)

2026-08-18 20:39, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> /goal build and settle the ENTIRE nmp-publish and ALL related simplifications, removals, including running the canary through its tests and validating things work as expected for real. This should be a clean work and the whole codebase should end up cleaner -- no rationalizing "second gate" or "exceptions" or "escape hatches' NO gimmicks allowed. Clean design, no backwards compatibility. Less code, less symbols, less codepaths is better; lean in on simplification. Wherever there's a fork in how to design implement something I always want both A) what's proper and B) what's simpler. I'd rather have something properly architected and simple than covering a bunch of edge cases that are completely irrelevant. No insane machinery.

2026-08-18 21:42, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> … We want clean interfaces, with SRP properly applied.

2026-08-18 21:44, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, in a `/loop`
instruction for a recurring review.

> > "prevented user data loss." ----> there is no data to be loss! there are no consumers of this! I told you, the database is just a fucking cache for the most part.., thats why fault tolerance is not important!

2026-08-19 05:49, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. The quoted phrase
"prevented user data loss." is the agent's words the user was answering. *Adjacent* (event-store).

> focus only on the rust part, let the swift/kotlin shit break away; I need rust to be workable as soon as possible

2026-08-19 07:47, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`

> … I want to remove actual functionality, actual guarantees that are building a bunch of machinery that is really, really not worth the effort.
> …
> I actively want to drop complex features and guarantees that might not justify the insane complex design for a minor gain.

2026-08-19 08:18, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`

> just because something doesn't have, seemingly, external consumers, doesn't mean it should be cut

2026-08-19 09:08, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`

> yeah, I hate "atom", I hate "lane", "generation", "demand" these are terrible terrible names

2026-08-19 09:11, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`

> you know what would be good? send a subagent to investigate how: NDK, applesauce and welshman libraries internally name their related concepts -- I want to correct the names nmp uses internally because "atom", for example" it's a COMPLETE garbage name

2026-08-19 09:12, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`

> … these justifications are so fucking backwards I want to cry.... who cares what dependencies it has right now?!?!?!?!? are you insane??!?!?!?! "no, the creation of an electric engine is not a good idea because most vehicles use steem engines"

2026-08-19 09:34, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`, answering an agent
that argued against moving code because of its current dependencies.

> let's think really hard about build a full on e2e test, exactly like the canary one, but in rust; the goal is to make that API surface consumer really sleek, and put a bunch of very corner case features into it so we can design nmp's surface based on this immediate product feedback -- don't build towards what NMP's surface is like today -- let's build towards what a really good interace would look like …

2026-08-19 14:58, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Adjacent*
(e2e-apps): the public surface is designed from a real consumer app.

> … we should focus on the rust part, ignore the ffi, swift, kotlin stuff until we are able, and IF we are able (I seriously have my doubts we can salvage this codebase), to clean things up, remove all the churn.
>
> Until I greenlight this we should even consider completely deleting all ffi/swift/kotlin code in a way that we can bring it back in pieces when/i the moment comes

2026-08-19 15:05, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`

> the reason why I'm deleting everything now is because the current state of the codebase is everything is poorly designed and broken -- not because I dont want the features

2026-08-19 19:35, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`, after an agent reported that
the native (FFI) crates and the test estate had been deleted that day.

> I still want all the stuff, cross platform, delta based publishing (i.e. "follow bob" example), but the current codebase is severly broken

2026-08-19 19:35, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. The Rust-only focus of
07:47 and 15:05 is about sequencing; cross-platform support stays wanted. fava2 today is Rust only
(A1).

> … the design should seriously fight against accepting huge crates or modules that expand multiple responsibilities and instead, when necessary, favor thin composition of carefully design external interfaces with clear repsonsibilities boundaries and state ownership. Imperative programming should be highly fought against (pragmatically, not dogmatically), but we want to lean towards signals, functional programming, and state being locally consistent and clearly owned.
> …
> let's ensure that, just because today's it's not implemented in this way (SPECIALLY because its not implemented this way!) that the spec does gather that we want signing to go through one door instead of being something that each part has to figure out.
>
> Let's ensure that the spec also captures that we want stuff like a crate that is able to provide this nip02.follow(bob) or nip29.bookmark_group('groupid', ['relay1']) / nip29.bookmark_relay('relay2') and the antagonist .unfollow, .unbookmark_...() and other fucntions like that, or nip65.add_read_relay() or blossom.add_media_server('https:///...') and that building this functions should be built using primitives of the delta publishing thing that captures the intent and then each module (nip02, nip65) can navigate *how* to apply these deltas.

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`, while an agent wrote a
requirements document for rewriting NMP. *Adjacent* (accounts, publications, protocols): one
signing path; protocol crates offer operations built from the publishing primitives.

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, but primitives should be carefully designed instead of, for example, having many different ways of construting an event.
>
> In current nmp parlance (not that this needs to carry over, and we probably shouldn't have code samples in this spec other that obvious pseudocode (we don't want implementors to overfit on reusing bad mechanics from the spec or from current nmp's codebase [we should make this an explicit mandate: just because it was implemented or named in one way in current nmp doesn't mean it's right, if it were a source of correctness we wouldn't be needing to rewrite the whole damn thing!])
> …
> but this react function wouldn't roll it's own functionality, all it would be doing is packaging the right primitives
> …
> again - this is all just pseudocode, I'm just making a few points

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. The elided lines are an
`EventBuilder` and reactions example; the user marked it as pseudocode.

> RouterQueries, RouterObservation => no, why does this need a special vocabulary? why can't it just be the existing types for that? I don't like these "Router*" things, sounds like a hack

2026-08-23 19:07, Codex session `01a02ff6-64ec-7b92-9e1d-d6188d6b440f`, rejecting two nouns an
agent proposed for routers' access to queries. *Adjacent* (routing).

> maybe this is bikeshedding and we can just go with Routing* names? idk

2026-08-23 19:30, Codex session `01a03005-91d8-7e22-9917-70b0990ed09c`, in a parallel session on
the same names, after an agent explained name collisions. Recorded as ambivalence: the user
floated `Routing*` names without settling them.

> I want vocabulary entries to require an actual signature from my pubkey.
> …
> That way your fucking agents can't fucking fake my approval

2026-08-23 19:37, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. The elided part specifies a
signing web app. Changed by the 2026-08-26 12:36 entry below.

> … anything "Evidence" is a terrible name. Super generic bullshit. like "state" …

2026-08-23 21:34, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`

> recall the WHOLE point of what we're doing here is to ensure that making a client using fava is a good developer experience; any blocker should be an immediate stop; not building machinery around fava problems

2026-08-24 06:32, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`, while an agent
ported a test client to Fava. *Adjacent* (e2e-apps).

> Obviously, clean break, no backwards compatibility, bullshit, or anything like that

2026-08-24 08:09, Claude Code session `cce992c3-cea6-4ec2-8bd3-19499ef52426`

> ok, so we need some kind of script that will generate a full list of all public/exported symbols that any crate provides; that script should ensure that each crate's readme.md lists everything and doesn't list stuff that's no longer relevant.
> …
> and it should be CI gated such that we cna't merge without modified crates don't miss updating the readme …

2026-08-24 08:44, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Changed by the 2026-08-30
05:11 entry below.

> just fyi, and you should make sure this is in agents.md, there are no public consumers and we are in the very early stages of designing fava -- so we SHOULD lean in on breaking interfaces and NEVER concern with changing architecture, design, interfaces, expectations, etc

2026-08-24 11:12, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`

> did you see my note on "but realistically, where are these unbounded inputs/iterators coming from? “caller-controlled” but it’s coming from the app using fava — I don’t understand the threat model" ?

2026-08-24 12:53, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, after an agent bounded an
input to protect against "huge" or "hostile" inputs. Input from the app is not a threat.

> and always keep in mind, and so should your subagents, we have no external consumers and this is THE right time to make changes to architecture, so backwards compatibility / existing interfaces / modules, etc are 100% not a concern.

2026-08-24 13:13, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`

> the whole point of composition is that these higher level crates compose on the primitives and are SIMPLE! they dont need to reinvent the fucking wheel!!! if an even comes to them that's fucking it, it should be decoded, we are not going to check in this crate "is this signature fucking valid?", oh what's the hash of the event, oh no! it doesnt match what I expected! Oh no! it has 6 tags, oh my god, the humanity! we can't have more tha 4 tags!!!! …

2026-08-24 13:37, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, about the simple-groups
crate. *Adjacent* (protocols).

> … This is SO fucking obvious, you better fucking generalize the fuck out of this to ANY other crate; yes, I want fucking SRP and composition and proper fucking software engineering, not fucking every single crate reinventing electricity, atoms, the sun. Each fucking crate should concern itself with what it fucking does, not with the rotation of the axis of the fucking earth!!!

2026-08-24 13:40, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. An agent had written that
protocol decoders accept ordinary events and decode only their protocol's meaning, without
verifying trust, ids, signatures or generic bounds; the user agreed and extended it to every
crate.

- An agent wrote "NIP document numbering does not define crate boundaries"; the user answered
  "fucking tattoo this shit on the fucking agents.md" (2026-08-24 13:45, Pi session
  `01a03010-045c-7aeb-b3c1-9c0876893281`). *Adjacent* (protocols).

> precisely for all these fucking stupid validations is why I want to have a list of all the symbols in the whole codebase; because you constantly add shit that's just not fucking needed! …

2026-08-24 14:02, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`

> if it's basically just a type wouldn't it make sense to put it in maybe fava-core or something? feels kinda overdoing it to have a crate that just defines something as basic as interface contract of publishing -- but maybe I'm totally wrong -- just sounds like a bit dogmatic to me

2026-08-24 20:24, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, after an agent explained a
contract crate as existing so another implementation could replace it. An idea, not settled.

> … part of the goals of the canary app is to identify poor DX, api surfaces that need better APIs, less boilerplate, better DSLs, etc …

2026-08-24 22:27, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. *Adjacent* (e2e-apps).

> actually it is approve all names, because agents make up complete bullshit and yagni shit and names is the best ROI in identifying when something smells bad -- I don't need to read an entire spec to realize when a name feels weird, broken, inventing fake concepts, duplicating shit or adding unnecessary complexoty

2026-08-25 16:33, Codex session `01a039bd-5819-76c3-80dc-0f577b0d9df0`, correcting an agent that
had said the name review would filter names.

> ContactListRowEvidence? huh? didn't we say we were going to call things FollowList and that `Evidence` was completley banned as a name anywher?

2026-08-26 12:22, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`

> signing ready package? what signing ready package? motherfucker stop bothering me with the symbol signing -- merge without the approval motherfucker!

2026-08-26 12:36, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, after an agent said a merge
would wait for a signing-ready package and 22 signatures. This changes the 2026-08-23 19:37
request: unsigned names do not hold up a merge. Signing itself was deferred, not withdrawn
(2026-09-02 21:51 and 2026-09-06 13:20 below). The name review itself (2026-08-25 16:33) is not
withdrawn.

> … always err on the side of validating LESS than OVER-validating …

2026-08-26 12:52, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`

> btw, there's a ton of invented "checks" that are totally made up, 4096 blah blah, 4kb of blah blah -- maximum amount of tags -- you've mentioned a bunch of this shit. if those stupid limits are there because of some stupid rust thing that requires having some limits, I'm fine with keeping them I would rather we don't but ok, whatever, if we must keep them, we keep them -- but if we can get rid of them that would be a lot better. …

2026-08-26 13:30, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`

> but why? why can't we get rid of boundedness itself?

2026-08-26 13:49, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, answering an agent that
kept finite bounds on queues and concurrent work while removing invented numbers.

> if something sucks on fava stop -- nip29-test is just a DX tester of fava -- you shouldn't try to benf nip29-test to work around fava suckiness -- we want to fix fava

2026-08-26 14:17, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`. *Adjacent* (e2e-apps).

> … definitely having both fava_simple_groups::management::create_group and fava_simple_groups::create_group isn't right. …

2026-08-27 11:12, Codex session `01a042e6-f7e8-7b51-a63c-b95bc82ec1cb`

> … the whole point of e2e apps is to prove and guarantee that things work and that fava and its creates and features are really really fucking good, a bad DX is as bad as a failed crate that doesn't do what it's meant to do.
>
> so when building e2e apps we must not only check that things work as we expect, but also that the e2e app doesn't need to do any unnecessary ceremony, bend over backwards to accommodate some unconfortable design, or that we ask the app to do things that fava should provide its users.
>
> This is absolutely fundamental. …

2026-08-27 20:50, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. *Adjacent* (e2e-apps).

> … this violates the "don't over-validate things" -- if the developer calls it like that just send it to the relay like that --- minimum validation

2026-08-28 12:57, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`, refusing an agent's test that
empty or over-bound inputs are refused before publication.

> This is TESTING surface! Even if any of that garbage reasoning made sense, which they absolutely fucking don’t, ALL of these data will be testing including the fucking private keys!!!
>
> This must COMPLETELY BE REMOVED, and AGENTS.md MUST BE CAREFULLY INSTRUCTED TO NEVER ADD ANY BULLSHIT SECUIRTY GUARDRAILS AND FUCKING RETARDED SHIT LIKE THIS!!!

2026-08-29 06:05, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`, about a guard an agent added
that classified hex strings as possible secrets.

> … but if the app chooses to use this crate, they are buying into the crate owning that replaceable provider stuff; so they shouldn't need to know about the internals of how the crate works inside of fava

2026-08-29 16:45, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`

> the point was to avoid applications having to know what something as internal/obscure as "materializer" from being something they need to handle/know about.
>
> that was it.

2026-08-29 17:51, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. *Adjacent* (protocols):
internal mechanisms stay out of what an app sees.

> to be clear, even without fava-standard or anything like that, fava-simple-groups should be the only one in control of saying "10009 edits? I got them" …

2026-08-29 18:42, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. *Adjacent* (protocols):
protocol meaning is owned by its protocol crate alone.

> … well this is obviously stupid and makes fava aware of fucking simple groups... fava shouldn't know simple groups crate exists or shit like that

2026-08-29 19:06, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`, about `fava` listing the
protocol crates it ships. *Adjacent* ([fava](fava.md), protocols).

> 1. Don’t even ask; of course. Check. Remove anything that’s dead code. Always (remember this) …

2026-08-29 23:12, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`

> Remove that; I don’t need it anymore. Nor the list of symbols it adds in the readme (remove it from all the readmes) and commit in main

2026-08-30 05:11, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. This changes the
2026-08-24 08:44 request: crate READMEs carry no generated symbol list, and no script checks them.

> … there aren't any other authentication mechanisms against a relay -- why split fava-auth and fava-auth-nip42?

2026-08-30 15:25, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Adjacent*
(authentication): no contract/implementation split without a second implementation.

> … those tests and, if there is any, the code that ensures that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`, about tests of how a
store reacts to a persisted shape "that will never be seen", since "there's literally nothing to
be migrated".

- At 17:58 in the same session an agent asked whether to keep a store's schema check and its test,
  which make a stale store refuse to open with a named error, or delete both; the user picked "Keep
  it (Recommended)". This changes the 17:54 message for that check. Whether the 2026-09-06 13:16
  goal below withdraws it is not settled ([Verification](verification.md) A16).

> … for sure there shouldn't be two enums for the same thing

2026-08-30 18:06, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`

- An agent proposed, among other folds, not carrying two sources of truth for one fact; the user
  answered "yes, on not carrying two sources of truth for one fact." (2026-08-30 18:12, Claude Code
  session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`).

> Is the poll workaround still in place or the design has been fixed?

2026-09-01 06:06, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. A poll is a
workaround, not a design.

> … e2e_rules_add({ title: "Never bend the E2E app to accommodate bad Fava DX", summary: "The whole point of E2E apps is to prove Fava can do things in a satisfying DX and that things just work. If the E2E app is doing unconfortable shit, then we should fix Fava, not fix the E2D app", priority: "MUST", content: "....", questions: [ "Is there a better way that Fava could provide so that apps would...?", "Does this feature artificially reduce what should be possible by the feature being demonstrated? e.g. e2e fava-accounts prohibiting having more than 5 logged-in accounts.", "Is there unnecessary boilerplate? e.g. e2e must remember which account is currently logged-in just to pass it in every fava.use_account(current-user) call" ] …

2026-09-01 11:36, Pi session `01a05c2e-ccd7-7a8f-bc6e-abde8c661f3a`. *Adjacent* (e2e-apps).

> yes, because even thogh I said like a million times that all this shit should just be state machines and signals you keep ignoring me and building stupid fucking garbage coupled everywhere

2026-09-01 15:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`

> why on fucking eatth is there a poll involved????!

2026-09-01 19:52, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`

> … Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always

2026-09-02 05:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, about a per-relay
list an agent flagged as unbounded.

> so you're saying "two consumers"... one is the examples thing you just added, the other are fucking tests?
>
> and because of that this shitty stupid thing can't be deleted? are you serious?

2026-09-02 20:59, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. A test is no reason
to keep code.

> I don't care, no need for the symbols to be signed yet, merge to main and clean upo

2026-09-02 21:51, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, after an agent reported
that nothing had signed the symbol policy and almost every symbol was unsigned. Merging does not
wait on signatures; "yet" leaves signing for later.

> identify worse offenders of polling, lack of clairty and containment of keeping state localized -- removal of ANY polling, ANY arbitrary limitation, relay connectivity as state machines should be the model to follow in everything that makes sense to apply
> …
> Extreme value on simplification, removal of unnecessary checks, unnecessary abstractions, unnecessary grandiose and unclear names, protection against extreme corner cases.

2026-09-02 22:14, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`, as a `/goal`
objective.

> The goal is to simplify the design a lot. What’s the smallest surface that satisfies most if the cases. Less rigidity. Less surface. Less checks. A LOT LESS BULLSHIT MACHINERY TO Satisfy INSANE COMPLETELY UNREALISTIC CASES. KISS

2026-09-03 06:17, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`

### fava2

> I want you to set up a new directory as a sibling of the Fava repo. Call it Fava two because clearly you are too useless. And she started with this bustle thing and rust and whatever the fuck else it goes. Completely blank, only only a hello world with Basel. …

2026-09-03 06:29, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. The message reads as
dictated: "Fava two" is fava2 and "Basel" is Bazel. fava2 starts here.

> … The idea is that I'm gonna start with a rewrite of all this fucking bullshit from a complete MVP standpoint, only focusing on what I wanna be able to do as a consumer of the fucking API.

2026-09-03 06:33, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. The same message asks
for example apps whose READMEs show how an app would use the API, and for the REPL harness
([E2E apps](e2e-apps.md)).

> now I want you help me create a completely abstract set of requirements, totally in english and in english-as-pseudocode. I want to create a long single markdown document that explains what I actually want and work exclusively on the very high level, focused on what things would look like from an app builder perspective. …

2026-09-03 07:28, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. That document was a
single product specification file, which these specs replace.

> … you know some of my very very high level preferences for architectural design
>
> * favour state machines or some thing that makes state transition very explicit
> * favour signals over cross-domain knowledge
> …
> * very pragmatic design -> prefer less surface over complete broad, all-corner-cases-coverage
> * any type of complexity must be clearly stated and guarded and extremely earned …

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, writing the prompt of
an architect agent for fava2. The elided bullet is about how the agent researches.

> more force on the names must be very properly and carefully crafted; it's absolutely fundamental to have good names for everything. nazi level of correcteness for nameness.

2026-09-03 07:57, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`

> … if I say "we need X" and it makes the design for "Y" more awkward, it's much better to be aware of it, perhaps the fact that it makes Y more awkward or weird makes "we need X" not worth it.
>
> all considerations for the design should be considered in the whole; all designs additions to be considered hollistically, perhaps a design to add X, making Y awkward means there's a better way to do both X and Y that hadn't been considered.
>
> everything is flexible. cohesiveness in the architecture makes things better

2026-09-03 08:03, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, rejecting an agent's
proposed principle "Don't redesign what you weren't asked about".

> strict "nothing should poll", if something polls or would be better if it polls, 99% of the time there's a better design to be had

2026-09-03 08:03, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`

> there's a careful balance between abstraction and simplicity -- some things are known to be hard and can be abstracted from the get-go. Most things don't warrant preemptive abstractions.

2026-09-03 08:04, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`

> 1. there should (almost) never be two ways of doing the same thing -- for example in fava we had routing engines having a different way of querying relays that was different to how apps queried relays. That's an immediate tell of a bad design.
>
> 2. constructing solid primitives that do one thing well unlocks cleaner design.

2026-09-03 08:06, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`

> revise, revise, revise; just because something is *currently* designed as X doesn't mean is the right way. just because something is *implemented* as y, same thing.
>
> "current impleemtnation", "current tests", "current consumers" have literally ZERO bearing on what is true and what is right.
>
> There was consensus that the earth was flat for a long time, but that had literally no bearing at all on the shape of the earth.

2026-09-03 08:10, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`

> bias towards simplicity, bias towards deleting things, doing less things, supporting less things

2026-09-03 08:11, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`

> absolute bias towards validating what is strictly necessary.
>
> validating if an event has the right nostr signature is important for the protocol.
> validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them (i.e. if a kind:3 has tags [ ["p", "pubkey"], [ "chocolate is nice!" ], [ "p", "relay1.com" ], [ "p", "pubkey2" ] ] and content "I like fruit", if we need to read from the crate that implements support for follows (fava-follows) the list of pubkeys followed by that event we would see "pubkey", "pubkey2"; if we need to add a new puybkey3 we would write the event as-is, with all the stuff we don't understand or that is broken and just append the pubkey3 p-tag.

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Adjacent* (events,
protocols).

> would it make sense to loosen that so that validations *can* exist in case they add simplicity to the design? like what I want to avoid is unnecesary validations just because of super defensive programming that tries to basically protect the library from the developer *using* the library, which is super stupid

2026-09-03 08:18, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, about an agent's
rule "a validation you cannot trace to a protocol requirement is a refusal you invented". Asked as a
question; with 08:19 it loosens 08:14 toward allowing a validation or limit that simplifies the
design.

> but if there is some limitation we add because it makes something in the design way easier maybe it's worth the rigidity in terms of simplifying design

2026-09-03 08:19, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`

> it doesn't matter about outside consumers -- it shouldn't mention antything one way or another -- clean design is always the north start regardless of whether there are consumers or not. Complete fixation on clean design at all costs. breaking doesn't expire.
>
> "Nothing leaks into the app" => yes, maybe more like "internal names and procedures leaking into the app are signs of weakness and must be examined profoundly"
>
> "An app should be able to guess." => yes
>
> "Two readings means show both." => yes
>
> concurrency and performance are also important and should also be considered and weighted.

2026-09-03 08:30, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, answering an agent's
proposed principles, one of which was "breaking is cheap but not free". The earlier and later
statements that there are no consumers (2026-07-28, 2026-08-19, 2026-08-24, 2026-09-06,
2026-09-10) give the absence of consumers as the reason not to keep compatibility; this one says
clean design needs no such reason. Both lead to the same rule; the user did not reconcile the
reasons.

> 'silence is not a requirement' is strictly wrong -- it's the opposite -- I shouldn't have to state everything, I won't be able to. I expect proactive exploration of the space, proactive research (i.e. what else does adjacent libraries x, y and z do? what do they support? how do they architect this requirement?)

2026-09-03 08:32, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, rejecting an agent's
principle for the architect agent that unrequested things are not built. *Adjacent* (misc).

> we DO want nostr concepts on … -- we want to favour that vocabulary, we want to avoid current-fava bullshit vocabulary (e.g. "receipts")

2026-09-03 08:44, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, about the single
product specification file (elided). An agent had asked whether to use Nostr words such as
"outbox" and "app relays" there.

> … the agent should maintain cohesiveness on the design and should consider the right tool for the right job, jsut because the user uses an example to illustrate one part of the intended design in functional programming style, another with event based architecture, another as a monolith and some other stuff as imperative programming, the agent should defend a hollistic cohesiveness that is CORRECT.

2026-09-03 09:26, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The same message asks
that the user's ideas be turned into what is idiomatic for the language.

> help me design the new fava, read … as guidance of some (partial) requirements; how would we design this?

2026-09-03 10:27, Pi session `01a066ce-ccc1-7337-ae94-0a55fd9ec62b`. The elision is the single
product specification file these specs replace.

> this all looks a lot like the current architecture and APIs of fava -- I fear you overfitted to the examples on the spec instead of arriving at a design from first principles

2026-09-03 10:57, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`

> this approach just basically pushes all responsibility to the app.... this is not acceptble

2026-09-03 11:15, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, answering an agent's revised
crate proposal (`fava-event`, `fava-signer`, `fava-store`, protocol packages, `fava`).

> … given the requirements, if we take a step back and think from first principles, what would be the right type of architecture for fava to be implemented in? I'm interested in local state, with clear transitions and single ownership, strong primitives, possibly state machines for transitioning and owning state with derived projections? and how would state transitions affected surrounding and dependant features such that we can grow without requiring state and concerns leaking throughout different domains? …

2026-09-03 19:04, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`

> so I think maybe something useful would be to determine the high level ownership of the most important stuff, and start imagining the public interfaces apps would use and start deliniating the crates and responsibilities and stuff like that. …

2026-09-03 20:25, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. The same message asked for
those to be written as architecture documents, which these specs replace.

> `fava` as a crate is an absolute terrible place to put all ownership; it will grow into owning everything, peaking into everything -- its going to grow into being a massive god thing that manages everything instead of the design being a spontaneous build up of locally consistent states and responsibilities.

2026-09-03 20:32, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* ([fava](fava.md)).

> … it should be perfectly possible to be offline, publish a kind:1 p-tagging someone's pubkey
>
> the event becomes immediately visible (as unsigned if the signer is not yet available because we're offline) in observers that have filters matching the new event.
>
> Once we go online the publishing continues. …

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. The first line of the message
asks for a local-first document. Specified in [fava-publications](publications.md) and
[fava-subscriptions](subscriptions.md).

> … The MVP should be able to satisfy the requirements of ~/Work/mosaico project
>
> * 1 relay
> * nip-29 support
> * multiple keys signing events
> * no nip42 support needed
> * reactive queries …

2026-09-03 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Changed by the 2026-09-06
19:24 entry below.

> the main thing I want to ensure with the overall architecture is that no single part of Fava can grow out of scope and derail things; all prior attempts at building this have resulted in massive complexity coupling everything together, and making state completely impossible to decouple, with leaks everywhere; that is the MAIN thing I want this architecture to protect -- if a part of the system becomes completely wrong and bad and I need to start it from scratch, what I would want is for the poison to be completely contained to that specific module/crate -- that's why I'm now insisting in state machines, local state with very clear boundaries and ownership and ensuring that things are streams and signals; i.e. if a publish fails because of X that should be of no concern to publish() [this is just ONE example of MANY], when whatever prevented the rest of the system from being in a state where a publish() can succeed, publish() should resume without it having to have ANY awareness of what was happening, all it knows is that it wants to publish eventX to relay1, anything outside that is completely irrelevant to it, but when eventX becomes publishable to relay1 then things proceed automatically (i.e. eventX gains a signature because the signer that was offline comes in and accepts signing it, or relay1 comes online, or we go online, or relay1 accepts our authentication, etc, etc)
>
> Again, this is just ONE example, but in prior attemtps publish() had gained knowledge of "is the relay autheenticated?" "do we need authentication from the relay?" "is the relay connected", "is the signer present?" etc etc etc
>
> advice on this, again, just an example, this methodology needs to apply to the whole system

2026-09-04 11:32, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`, as a `/goal` objective.
*Adjacent* (publications).

> this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`, as a `/goal` objective.

> install ../symbol-gate in this codebase -- no limits in terms of CI and stuff like that, I just want
> to have a list of public symbols and be able to sign acceptance of them.

2026-09-06 13:20, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`, as a `/goal` objective. The
user asks again for signed acceptance of public names in fava2, with no CI gate
([Verification](verification.md)).

> create README.md for each crate -- each crate's readme should explain in simple terms the purpose, responsibilities, owned state.
>
> it should also include code samples of functional things that can be done with that module using realistic public interaces. All code samples must be 1) focused on functional code (i.e. no need for required boilerplate code and stuff like that), 2) be real code that, when extended with all required setup and `use ...` etc etc actually works and does what we expect it to do. …

2026-09-06 13:49, Codex session `01a076f8-f2ec-7c71-afe7-8649653db631`, as a `/goal` objective.

> … 1. removing the mosaico mvp part (any mention of mosaico should be removed) …

2026-09-06 19:24, Codex session `01a0782c-7cbd-75f0-ae2e-ca38108af1c0`, editing the fava2
architecture pad. This changes the 2026-09-03 21:52 MVP: the Mosaico MVP and every mention of
Mosaico leave the architecture.

> that surface DX is too verbose, leaks too many details to app-level
> …
> I want the minimal boilerplate possible for an app to be able to do stuff like the following (pseudocode!)
> …
> * shouldn't all queries are reactive queries, shouldn't they be?
> * "tag_scalar"? what the hell is that? that's a very obscure name
> * "EventSelection*", "ValueField", "scalar", "ValueSet".... what are all these weird names?
> * routing is always automatic *unless* the app specifies relays explicitly: fava.publish(builder.with_relays([relay1, relay2])) or fava.subscribe(Query(\<filter>....).with_relays([relay1, relay2]))
> * separating "ReadRelay" and "WriteRelay" as a type is kinda strange; doesn't the context tell us if we're reading or writing already? why separate it? …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The pseudocode examples
(elided) are illustrations. *Adjacent* (subscriptions, routing, scope).

> how about instead of working at a piece meal you provide a complete document exploring the full range of what a normal nostr application would use -- let's simulate it would be written using some kinf of TUI or something, the rendering itself is not important and should be kept minimal, instead of boilerplaty on the TUI/rendering stuff -- keep the main thing the main thing, which is, designing a great DSL that explores all corner cases of the full breath of the high level things that Fava needs to provide to apps, from local first, to dynamic routing, to simple groups support, to publishing, reposting, quoting someone else's event, following/unfollowing. some relays requiring authentication, queries might be reactive, there are different accounts that the app can switch from. Etc.
>
> optimize for a great DX/DSL with minimal boilerplate (but without recurring to packages that just pack the boilerplate, for example in fava v1 the agents just build a fava-*-standards packages that just packages the boilerplate so that it wouldn't show up, but just because we put all the boilerplate in a single place that forces the dev's hand completely, that just moves the boilerplate from A to B. We still want developers in control. …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The rest of the message
proposes an exploration document and its layout.

> … 7. I really dislike the Loading/Ready/Incomplete states; we should just report outcomes, not interpret them / label them.
> …
> IMPORTANT: these are just wild ideas, and perhaps completely NON rust idiomatic, so don't try to humor me at the expense of creating something that feels unnatural, or that will have bad architectural consequences down the line in anyway or bad performance implications or anythig like that. …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The elided example reports
per relay whether it sent EOSE, which relays are still connecting and which refused the REQ
([fava-subscriptions](subscriptions.md)).

> … 2. for the memory budget, yes, that sounds good -- we should probably use an actual lru crate instead of implementing our own?

2026-09-07 09:26, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, agreeing to an agent's memory
budget. *Adjacent* (routing).

> … there should be no "public" bullshit on it... things need to be PROPERLY named... making up stupid names is INSANELY bad. YOU MUST NEVER DO THAT AGAIN. NAME THINGS PROPERLY AND TAKE PROPER CARE OF HOW TO NAME THEM!

2026-09-08 12:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, about an option an agent named
`--public-read` for reading from an ordinary relay.

> how are we doing on architectural cleanliness, SRP, clarity on state ownership and transitions, signals or other primitives being used to propagate side effects instead of imperatively mutating dependant state of unrelated or cross-boundary dependents? I want to have an exquisite architecture before any type of higher level work is built on top of the foundation.

2026-09-09 07:32, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`

> shouldn't modules or crates or whatever just say "I want to publish to relay A" that means there's a demand for a connection to relay A, whenever it's satisfied the publishing happens as a side effect of that relay being connected. When the publishing is done or abandoned for some reason (e.g. the user cancels the publishing) the demand for that connection is removed.
>
> It's up to the relay pool code to decide "we need to connect", "we need to disconnect"
> …
> I'm speaking in very course, directionally correct ways, what I'm saying is not to be taken literally, it's just how very very high level it should work. …

2026-09-09 12:30, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. The elided part applies the
same to REQs, with sharing by reference count; specified in [fava-relay and fava-relay-pools](relays.md). *Adjacent*
(relays, publications, subscriptions): work states what it needs; the owner of the resource
decides what to do.

> … crates should present and receive demands, manage their own state, signal readiness, and remove all insane coupling and stupid yagni abstractions -- I'm pointing in a direction, not to be taken literal in what I'm saying -- use common sense. …

2026-09-09 21:48, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`, as a `/goal` objective.

> ALL of this could be MASSIVELY simplified; this is ALL still MASSIVELY glued together.
>
> * why is `fava` orchestrating work at all? why does fava need to pass around delivery messages, translate things at all???
> …
> This is just a gross/coarse example, not to be taken literally.
> …
> A crate says "I need this" (e.g. a route to publish, a route to REQ) and things react and propagate!!!! …

2026-09-10 08:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. The elided example walks a
publication through routes, relay demand and per-relay results. *Adjacent* ([fava](fava.md),
publications).

> read the pad fava2/architecture -- doesn't the stuff that was written there point agents against this idea of putting all this coupling and glue and embrace signals, constraint ownership and all this stuff? …

2026-09-10 08:39, Pi session `01a08a4c-c111-748f-80bf-21a872f8c030`

> … is the attach necessary? if I'm asking for something that demands complexity somewhere else or something like that dont just blindly make things happen, maybe I ask for some sugary DSL that adds a ton of compleixty somewhere else, if I don't know about the tradeoff then I can't assess whether things are worth the trouble. …

2026-09-10 11:45, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`

> … this should be a VERY normal process for ANY subscription; if there's any boilerplate bullshit or any work outbox router has to do just to say "this new event came in on this observation", then we need to fix that on the subscription side, not add fucking bullshit boilerplate in outbox and in ANY OTHER FUCKING THING THAT CONSUMES FUCKIGN EVENTS!
> …
> adding that or any kind of artifact code to make a router (or ANY fava crate) need to do ANYTHING special to call onto ANY part of fava is an absolute disaster and we need a better approach.

2026-09-10 11:59, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (routing,
subscriptions).

> " Old Stopped records read" -- there are no old stopped records! there are no consumers of this shit you fucking retard!!!!
> …
> MaterializationState => WHAT??!?!?!?! FFS! this is completely irrespective of fucking publication! and oh my god what an insane bad name!!!!!! "materialization state", what does it mean? wow, that must be some quantum physics shit, right? no, it means an event is signed... aah, ok... great …

2026-09-10 18:52, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The elided part
rejects REQ states and other names; specified in [fava-relay and fava-relay-pools](relays.md).

> that sounds good, /opsx:propose

2026-09-10 21:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. At 21:02 the user had
asked what "signals meaning 'reread'" meant. The agent answered that a signal only says
"something changed" and whoever hears it reads the current value, and asked the user to confirm
"Signals only say 'changed'; values are read fresh", that a changed request gets a fresh route with
unneeded REQs closed, and that publish fixes `created_at`; the user agreed. *Adjacent*
(live-values, routing, publications).

> … An algorithm to match incoming events with watchers obviously needs a properly optimized algorithm that’s stress tested and with its performance measured. …

2026-09-11 12:06, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (events,
verification).

> Also, send an opus agent to design and sonnet agent to build a competing event cache store so that e ensure the event store is not coupled to the current implementation. Make an SQLite adapter for event store that competes with Redb.

2026-09-11 12:08, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent*
(event-store): a second implementation proves a contract is not coupled to the first.

> … Always optimizing for clean architecture, /cohesive /simplify SRP and very clear and clean ownership of responsibilities, signals, and stuff like that. Use your own judgement. Full on autonomy mode.
> …
> No hacks, no backwards compatibility. SRP. Clean crates. No leaking of boundaries or unnecessary coupling of different concerns. Add a 2h loop as well wondering “what does fava2 need to support/do to enable normal client developments, perhaps keeping notes of stuff that applesauce, NDK, Welshman, quartz nostr libraries provides for a great nostr development experience.
> …
> We want PROPER JUDGEMENT and a lot of extra atenttion to names (crates, structs, methods, functions) chosen and APIs that each crate exposes. Ensuring good names and clean responsibilities on those interfaces is the absolute key.

2026-09-12 09:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The elided parts set
up review loops and the e2e REPL work ([Miscellaneous](misc.md), [E2E apps](e2e-apps.md)).

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it …

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, rejecting an agent's
proposal to drop `count()` because no app used it. *Adjacent* (e2e-apps, subscriptions).

Superseded on 2026-10-22, when the user said “complete delete the event counting `count` code from everywhere, like fava, fava-events, etc etc shouldn't support .count({ some filter ... }) -- I don't want to have support for that yet, so delete from docs, specs, readme, structs, code, etc etc etc”. `count` is no longer required.

> The main performance measure im interested in is the multiplexing of incoming events from different su subscriptions to different observers

2026-09-14 06:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (events,
verification).

> can you, for the love of fucking god stop overcomplcating things???!?! why on earth would event-cache-stores' save FORCE implemetnations to return a result of what happened, return a commit number, why? DO LESS. BE LESS FUCKING MIDWID-CLEVER-- WHY ARE YOU ADDING ALL THIS SHIT I NEVER ASKED FOR!?!?!??!??!?!?!?!?!

2026-09-14 13:53, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. *Adjacent*
(event-store).

> I DONT CARE YOU ARE NOT PROPOSING THEM! YOU ARE SUPPOSED TO MAKE THINGS /cohesive NOT ADD HACKS ON TOP OF FUCKING HACKS YOU FUCKING PIECE OF WORTHESSS SHIT!

2026-09-14 14:10, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, after an agent asked
whether subscriptions should be only the stream.

> YOU JUST FUCKING LOVE ADDING DOORS TO DO THINGS IN A MILLION DIFFERENT WAYS DONT YOU MOTHERFUCKER?!?!??!?!?!

2026-09-14 18:31, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, about an agent's
separate path for search results.

> every time you say "nothing in production calls" when you are talking about a FUCKING LIBRARY, don't you realize how fuckign retarded that sounds???

2026-09-14 18:34, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. A library's callers are
apps; having no caller in the repository does not make an API unused.

> but if everything needs it, why does everything need to explicitly name it? that's what I guess I'm asking about, it just all looks so boilerplaty

2026-09-15 09:43, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, about naming live values in
subscription code. *Adjacent* (live-values).

> there is no special path for watch/query/count.... everything is the same! exceptions are ALWAYS a tell that you are overcomplicating things

2026-09-19 07:26, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. *Adjacent* (subscriptions).

> there are some names that are very obscure like "Core", right? a name like Core is not good because it can mean a million things

2026-10-01 07:48, Codex session `01a0f66e-9ce2-7193-9794-20567169c8a2`. The user was responding
to an explanation of the private subscription type `Core`.

> identify bad/generic names like this thorughout the entire codebase and recommend imporvements and/or $simplify / and/or $cohesive -- if some code can be simplified,removed,etc that would be a gain, not something to fight.

2026-10-01 07:56, Codex session `01a0f66e-9ce2-7193-9794-20567169c8a2`. The user requested an
audit and recommendations across the codebase, including simplification and removal.

> I want fava2 to be possible to be used to also CREATE relays, similar to how khatru and other libraries -- perform some research and jot down notes into a $pad to we can $hash-out

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
The user requested research and a pad for discussion.

> let's start high level in terms of requirements of what fava should provide as public facing UX, the goal is not to create a completely separate product but rather for fava2 to align itself more with providing a robust set of primitives that are so composable that even a relay can be created without rearchitecting things explicitly to support that goal but rather to make fava less coupled with the intent of creating clients exclusively

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
This broadens the earlier client-focused direction: start with public-facing requirements for
composable primitives. A separate relay product or a chosen relay API is not requested.

> don't only research khatru, research other nostr libraries/frameworks that can be used to create relays

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
The comparison must cover other relay-building libraries and frameworks too.

> This is just an example, don't think that this feedback applies only to this VerifiedEvent -- what I'm pointing at is that responsibilities need to be owned much more cleanly by the different crates.
>
> Don't narrowly take all this feedback specifically to the areas I'm correcting; understand the underlying current because you are keeping WAY too much complexity that's absolutely no warranted at all! KISS!

2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. The examples concern
cache policy encoded in a shared type, repeated checks across boundaries, and publication recovery
phases. The correction applies to the whole design, not only those names. The concrete rulings are in
[Boundaries](boundaries.md), [fava-events](events.md), [fava-event-store](event-store.md),
[fava-signer](signer.md) and [fava-publications](publications.md); no replacement interface is approved.

> make the swift bindings using ffi or uniffi or whatever is called, use digdig to read my preferences in terms of behavior of how I expected nmp / fava to behave in terms of makign iOS apps that are powered by it. Design, architect, no hacks, no bullshit, and make an ios app that showcases that things work

2026-11-06, Claude Code session (exact id and UTC time unavailable). This changes the 2026-08-19
15:05 "Until I greenlight this": native code is wanted now. The design is in
[Swift bindings](swift-bindings.md); A1.

### Requested, not met by master

The user decided these; master does not do them.

- Cross-platform support: "I still want all the stuff, cross platform" (2026-08-19 19:35, while
  rewriting NMP). The same day the user said to focus on Rust first and bring native code back "in
  pieces when/i the moment comes", "Until I greenlight this". On 2026-11-06 the user greenlit it:
  "make the swift bindings using ffi or uniffi or whatever is called … and make an ios app that
  showcases that things work" ([Swift bindings](swift-bindings.md)). Master is Rust only (A1).

### Unsourced

The standing-rules pad lists this as one of the user's rules; the user confirmed the signal half
on 2026-09-10 21:09 (above), but no words of the user's state this sentence. It stands as part of
A3 until the user confirms it.

- "Derived values compute on read and are glitch-free."

### Event-flow decisions

> … Remember that the goal is to simplify the design and remove surface as much as possible. …

2026-10-17 10:45 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Direction
for the bounded event-flow change, not an independently testable product feature.

> … Yes, fava-observations can own the last matching and final selection. KISS; none of this needs to be 100% perfect: simplicity is preferrable.

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Accepts
small races rather than machinery leaking outside the cache; the full owner split is specified in
[Boundaries](boundaries.md), [fava-events](events.md) and [fava-observations](observations.md).

### Actual crate names

> well fucking fix the naming FUCKING EVERYWHERE YOU FUCKING PIECE OF SHIT -- things should be referred to by their actual fucking name consistently!!!!

2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC message time
unavailable. Crates use their actual names in prose, headings, links, diagrams and agent work.
This applies throughout the repository and explanations, extending the earlier README-only
interpretation. Actual Rust identifiers and verbatim user quotations retain their spelling.

### Coherent event queries and responsibility wording

> yes, agreed with all the out of scope findings:
>
> this needs proper fixing, not just removing the terms.

> you are supposed to fixed nouns and knowledge that leaked into fava-events; why the fuck are you proposing a complete redesign of the boundaries and responsibilities of fucking fava-events?????!!

> stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

> Implement the plan.

2026-10-20, current Codex conversation; exact UTC times and session identifier unavailable.
The approved scope corrects leaked consumer/source knowledge and coherent queries while preserving
the existing owners. [Boundaries](boundaries.md) and [fava-events](events.md) hold the implementation
decisions; the assembly role called `fava-core` here is the existing fava crate.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
This corrects event terminology throughout the repository and agent explanations.

> "relay facts" is another stupid fucking bullshit term
>
> EventRecord having "content" as the property that holds the fucking event... also insanely stupid; how on earth is that not just called "event"???
>
> EventWithRelay { event: FavaEvent, relay, seen_at: timestamp }
>
> or something like that

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shape is illustrative. The current event-valued field already is `event`; the separate
`Event::content` is the Nostr content string.

### Incremental observation delivery

> "That copying follows from complete, immutable, flat snapshots after every change" => I never asked for this fucking requirement! Who the fuck said that I wanted that?? Why all this hard stuff? why don't we we just tell the consumer "yo, this new event arrived", "yo, this event id x is deleted, remove it", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things

2026-10-22, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. [fava-observations](observations.md#incremental-event-delivery) records the approved
delivery plan. This changes observation output, not readable live state elsewhere.

### Event construction ownership

> it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like

2026-10-26, current Codex conversation; exact session and UTC message time unavailable. The
complete request and the README-first contract are in [fava-event-builder](event-builder.md).

### Key terminology

> it looks like there are many places where there's a confusion between public key using bech32 encoding
>
> public key is ALWAYS hex
> secret key is ALWAYS hex (and should be called "private key", not "secret")
>
> nsec => bech32 private key
> npub => bech32 public key
>
> use subagents to explore and fix this comprehensively and consistently

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.
This corrects key names and textual representations throughout the product. Historical user
quotations and third-party API identifiers retain their original spelling.

### Optimistic reads restricted to relays

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
unavailable. Approves separate current intended-relay associations in the shared cache, so
relay-restricted reads also show matching optimistic publications. The full request and chosen
owner split are in [fava-event-store](event-store.md#optimistic-reads-restricted-to-relays).
Confirmed relay provenance remains the meaning of `EventWithRelays`.

### Composable relay building (2026-12-03, 2026-12-05)

- On 2026-12-03 (current session; exact UTC time unavailable), answering an agent's assessment of
  relay-building options, the user chose Option B: a thin Rust-only relay-serving crate
  (`fava-relay-server`) over `fava2`'s shared primitives and `fava-event-store`, targeting personal
  and custom programmable relays plus in-repo dogfooding in `fava2`'s tests and REPL (replacing
  `nostr-rs-relay`), covering NIP-01, NIP-11, server-side NIP-42 `AUTH`, and write/read policy
  hooks. This resolves the 2026-10-07 relay-building discussion (A12).

> the fire and forget is fine; it's a small cornerstore -- there are no guarantees in life. that's fine that the relay answers with OK true meaning I accepted this event... whether its persisted or not.. its fine if its not fully guaranteed. Yes, perhaps adding a flush() would be useful for shutdown though.

2026-12-03, current session (exact UTC time unavailable). Answering whether `fava-event-store`'s
fire-and-forget writes fit `fava-relay-server` and whether shutdown `flush()` is useful. *Adjacent*
([fava-event-store](event-store.md)).

> let's just delete them -- we can revisit how to make the restoration of older versions work, but that's very much YAGNI compared to all this stuff youre pointing to

2026-12-03, current session (exact UTC time unavailable). Answering whether replaced rows stay in
storage for restoring older versions or are hard-deleted (dropping `EventCache::versions` and
keeping lightweight in-memory V1 rollback inside `fava-events`). *Adjacent*
([fava-event-store](event-store.md), [fava-events](events.md)).

> yeah, a reading error can return a result; sounds better for clients too, right?

2026-12-03, current session (exact UTC time unavailable). Answering whether storage reads and
one-shot `query().get()` should return `Result` while live `observe`/`subscribe` stay infallible.
*Adjacent* ([fava-event-store](event-store.md), [fava](fava.md)).

> 3. I would rather not hand roll http support; I would rather have a new depedency instead

2026-12-05, current session (exact UTC time unavailable). Answering an agent's proposal to
hand-roll HTTP/1.1 parsing with `httparse` for `fava-relay-server` instead of using a real HTTP
server dependency (A12).

> 4. I would prefer to not have to allow/reject any filter -- if there's no reason to have that validation of whether the filter received something known or not, then just dont validate it. If there's something beyond too-eager, validate-things-just-in-case, then I'm ok if for now we can't support unknwon filters. But we'd need to revisit that because supporting unknown filters would be good.

2026-12-05, current session (exact UTC time unavailable). Answering an agent's proposal to reject
unknown non-`#` filter keys during wire filter deserialization: unknown keys are ignored (matching
`Event::Deserialize`), with supporting unknown/custom filter fields noted to revisit later
(*Adjacent*: [fava-primitives](primitives.md)).

## Assumptions

- A16. **Relay wording (2026-10-22), type replaced 2026-10-23.** Describe which relays accepted or
  showed the event. `EventRecord` had `event: Arc<Event>` and
  `relays: BTreeMap<RelayUrl, Option<Timestamp>>` (no timestamp: an intended destination; a
  timestamp: an observation). It is deleted: `EventWithRelays` has `event: Arc<Event>` and
  `relays: BTreeSet<RelayUrl>`, only the relays that accepted (`OK` true) or showed (returned on a
  REQ) the event. fava-publications owns intended relays and supplies their temporary
  shared-cache admission projection ([fava-events](events.md) A59).

- A15. **Event vocabulary (2026-10-22).** An `Event` is an event, signed or unsigned.
  `EventWithRelays` pairs an event with the relays that accepted or showed it; `Event::content` is
  the Nostr content string.
  Prose, identifiers and measurement labels use those names. Historical quotations retain the
  user's exact words; HTTP responses and function implementations keep their own vocabulary.

- A14. **Scoped coherent event queries (2026-10-20), implemented.** fava-events combines cache and
  caller-supplied query records into coherent event results. Equivalent source queries return
  ordinary records; their lifecycle stays with their owner. fava-observations keeps scoped
  admission and live state, sharing the pure model selector. This corrects A13's backfill-only query
  split without implementing the separate future worker/metadata target.

- A13. **Bounded event-flow composition (2026-10-17).** fava-events owns shared event facts;
  fava-observations owns filtered views and final selection; fava-subscriptions owns network demand; the
  required cache owns matching stored reads and storage behavior. fava assembles synchronous
  callbacks. The configurable memory LRU is one adapter, not a retention-mode framework.

- A1. fava2 is a Rust library with a Swift side under construction: each app-facing crate
  projects its own API through UniFFI behind its `uniffi` Cargo feature, a Rust command packages an app's chosen crates as one Swift
  package, and an iOS app in `examples/` proves it ([Swift bindings](swift-bindings.md)). The
  pipeline and the projections of `fava-primitives` and `fava-nip19` are on master; the other
  projections and the app are not. Kotlin uses the same projections when it is built; it is not
  requested yet beyond "cross platform".
- A2. "Consumers" of fava2 are apps. No app outside this repository depends on it yet, and no
  compatibility path is kept. The user gave two reasons, no consumers and clean design regardless
  of consumers ("breaking doesn't expire", 2026-09-03); the design follows the rule under either,
  so the arrival of a first consumer does not by itself bring compatibility back. Open: whether it
  does once the user says so ("until I explicitly say so", 2026-09-06).
- A3. A readable live state's change signal carries no value and means only that its state may have
  changed; a dependant reads the current value again and makes its own transition. The user
  agreed to this on 2026-09-10 21:09; that derived values compute on read and are glitch-free is
  the agent's (Unsourced). Observation event delivery instead carries the additions, updates and
  removals specified in [fava-observations](observations.md) A15.
- A4. Every new requirement takes one of five forms: new mutable state with one owner and
  explicit transitions; a value derived from existing state; outside work as an effect of the
  owner that needs its result; protocol meaning as builders, decoders or functions that build live
  values from subscriptions; or a new implementation of an existing boundary. A feature that needs
  another owner's internals, a synchronized copy or a root-level decision shows a missing primitive
  or a wrong boundary. This growth rule is agent-written; the user's words behind it are the
  containment demand of 2026-09-04 and "grow without requiring state and concerns leaking"
  (2026-09-03).
- A5. A crate exists when its owner stands alone, an app imports it separately, a second
  implementation of its contract exists, or platform dependencies must be isolated. NIP numbering
  does not decide crate boundaries (2026-08-12, agreed again 2026-08-24). The rule is agent-written; the user's words
  are "the right balance" between one crate that does everything and many empty ones (2026-08-15)
  and the questions about contract crates without a second implementation (2026-08-24,
  2026-08-30).
- A6. "Nothing should poll" allows timers for deadlines, protocol timeouts and reconnect backoff:
  a timer that waits for a known moment is not a poll. A loop that sleeps and rereads state to
  find out whether something changed is a poll and is not used in library code.
- A7. The validation fava2 does because the protocol requires it is signature and id
  verification of events accepted from relays ([fava-events](events.md)). Other validations exist only
  where they make the design simpler (2026-09-03 08:18, 08:19); input from the app is not
  defended against.
- A8. Multiplexing — events arriving on many relay subscriptions, verified once and delivered to
  every matching subscription and observer — is the headline performance measure. It is measured
  by fan-in, fan-out and per-observer latency; the thresholds and how the benchmark runs are in
  [Verification](verification.md).
- A9. No test asserts that an older persisted layout is refused ([Verification](verification.md)
  A16, [fava-publications](publications.md) A18): the 2026-07-28 22:53 and 2026-08-30 17:54 words and
  the 2026-09-06 13:16 goal rule them out. `RelayReply::eose` in `fava-subscriptions` was documented
  as a "Compatibility projection" of its status; it is deleted ([fava-subscriptions](subscriptions.md) A7).
- A10. Crate READMEs state what the crate is for and what it owns, and show real usage; they carry
  no generated list of symbols. Every public name is still reviewed by the user's name review
  (2026-08-25 16:33); the user signs acceptance of names in Symbol Gate (2026-09-06 13:20), and no
  gate makes a merge wait on it (2026-08-26, 2026-09-02).
- A12. **Resolved (2026-12-03, 2026-12-05).** Relay builders compose `fava2`'s shared primitives
  (`fava-primitives` for bidirectional NIP-01 wire framing, `FilterSnapshot` deserialization
  ignoring unknown non-`#` keys, and `FilterIndex`; `fava-event-model` for single-owner Nostr
  event verification and lifecycle rules; `fava-event-store` with `fava-event-store-sqlite`,
  `fava-event-store-memory`, or custom backends, hard-deleting replaced rows, surfacing `Result` on
  reads, and exposing `flush()`) with one thin Rust-only serving crate, `fava-relay-server`.
  `fava-relay-server` uses a real HTTP server dependency (not hand-rolled HTTP parsing) to serve
  same-port NIP-11 metadata and WebSocket NIP-01 sessions, server-side NIP-42 `AUTH`, and
  caller-supplied write/read policies, without requiring client-only crates (`fava`,
  `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-signer`) and is
  dogfooded in `fava2`'s own E2E tests and REPL (retiring `nostr-rs-relay`).

## Design

fava2 is a Rust library of composable Nostr primitives for building apps, including clients and
relays. Relay builders compose `fava-relay-server` directly over `fava-event-store` and shared
primitives without client-only crates (A12). An app's
current client assembly runs through the `fava` crate ([fava](fava.md)) and uses it for everything
Nostr: accounts and signing, events
from the local cache and from relays as live results, publishing that works offline, relay
authentication, and routing. It is designed from the app's side: what an app asks for, what it
gets back, and what it sees change. Swift apps use the same API through its UniFFI projection,
designed and not yet built (A1).

### Owners

Each piece of mutable state has one owner, in its own crate. An owner makes its own transitions
and uses only the public state and operations of other owners. Readable owner state uses a live
value with a change signal (`Live` from [fava-live](live-values.md)); observation event delivery
uses the incremental callback in [fava-observations](observations.md).
A dependant woken by a signal reads the owner's current state and makes its own transition (A3).
Work that needs a resource states the need, and the resource's owner decides
what to do with it: a publication or a subscription asks for a relay, and the relay decides to
connect, send and close ([fava-relay and fava-relay-pools](relays.md)).

| Rust type or storage role | Crate | Owns |
|---|---|---|
| `Signer` | `fava-signer` | The signing trait, its NIP-04/NIP-44 encryption parts and their errors ([fava-signer](signer.md)); apps hold their signers |
| `FavaEvents` | `fava-events` over the required event cache | Shared knowledge, merging, replacement, deletion and expiry ([fava-events](events.md)) |
| `FavaObservations` | `fava-observations` | Filtered views, final selection and affected-reader delivery ([fava-observations](observations.md)) |
| `FavaPublications` | `fava-publications` over a `PublicationStore` | Publishing intentions, lifecycle and each relay's answer ([fava-publications](publications.md)) |
| Publication JSON storage | `fava-publications-store-json` | App-directory files, JSON encoding and terminal-file deletion ([fava-publications](publications.md) A18, A19) |
| `FavaRelayPools`, `Relay` | `fava-relay-pools`, `fava-relay` | Relay identity/reuse; each relay's connection, REQs, sends, AUTH and NIP-11 ([fava-relay and fava-relay-pools](relays.md), [Authentication](authentication.md)) |
| `RelayServer` | `fava-relay-server` | Incoming HTTP (NIP-11) + WebSocket NIP-01 sessions, slow-peer isolation, server-side NIP-42 `AUTH`, and write/read policy hooks over `fava-event-store` (A12) |
| `FavaRouting` | `fava-routing` | The installed routers and each request's route ([fava-routing](routing.md)) |
| `FavaSubscriptions` | `fava-subscriptions` | Relay routing and per-relay demand and progress ([fava-subscriptions](subscriptions.md)) |
| `Scope` | `fava-scope` | The defaults an operation runs under, including its signer ([fava-scope](scope.md)) |

The `fava` crate creates these owners, connects them and gives the app one entry point; it holds
no domain state of its own ([fava](fava.md)).

### Crates

| Crate | What it is |
|---|---|
| `fava` | Assembly and the app's entry point |
| `fava-primitives` | Nostr's values: events, ids, keys, signatures, kinds, tags, filters, relay URLs |
| `fava-event-builder` | The event-construction DSL, JSON drafts and finalization |
| `fava-live` | Shared live values, change signals and derived values |
| `fava-signer` | The `Signer` trait, its encryption parts and signer errors |
| `fava-signer-local` | A signer for a local key, with NIP-04 and NIP-44 encryption |
| `fava-event-model` | Event-level values shared by several owners |
| `fava-event-store` | The event store contract and its conformance suite |
| `fava-event-store-sqlite` | The SQLite event store |
| `fava-event-store-memory` | One configurable memory LRU cache adapter |
| `fava-events` | Shared event knowledge, merging and causal changes |
| `fava-observations` | Filtered views and delivery to affected readers |
| `fava-publications` | Durable publishing intentions, destinations and answers |
| `fava-publications-store-json` | JSON publication storage in an app-provided directory |
| `fava-relay` | One relay: connection, REQ, EVENT, NOTICE, AUTH, NIP-11 |
| `fava-relay-pools` | One relay per URL |
| `fava-relay-server` | Thin Rust-only NIP-01/NIP-11/NIP-42 relay-serving layer and policy hooks over `fava-event-store` (A12) |
| `fava-transport-websocket` | The WebSocket and NIP-11 HTTP transport |
| `fava-routing` | The router contract and the ordered pass over routers |
| `fava-router-app`, `fava-router-hints`, `fava-router-outbox`, `fava-router-fallback` | The four routers |
| `fava-subscriptions` | Relay routing and per-relay demand and progress |
| `fava-scope` | Operation defaults |
| `fava-feed` | One ordered list of events merged from several sources, and older pages on demand |
| `fava-follows` | NIP-02 follow lists as live values, and follow edits |
| `fava-profile` | Kind 0 profiles: reading and editing, an event draft |
| `fava-simple-groups` (pending implementation) | NIP-29 simple groups as live values, and builders |
| `fava-nip51` | The list primitive: public and encrypted items of any kind, an event draft whose private edits are encrypted before it is published |

A crate exists for one of the reasons in A5. The crates sit flat under `crates/`; the user settled
on directories grouped by purpose (2026-09-07 08:58), which [fava](fava.md) records as not met by
master. Dependencies point one way: `fava` depends on the
owners and on no protocol or router crate; `fava-feed`, `fava-follows`, `fava-simple-groups` and
`fava-router-outbox` depend on `fava`. fava-router-hints uses the
existing fava-event-store provider for its fixed cache provenance lookup ([Protocols](protocols.md),
[fava-routing](routing.md) A12). New requirements grow the product in
the forms of A4.

Each crate's README says what the crate is for and what it owns, and shows real usage (A10).

### Rules every area follows

- **One way to do a thing.** One path to query, one to publish, one to sign; two paths to the same
  fact means one goes. Flexibility comes from composing primitives, not from variants of them.
  Internal code, routers and protocol crates use the same public operations an app uses.
- **Each crate does its own job.** A protocol crate decodes and builds its protocol's events; it
  does not verify signatures, check ids or enforce generic bounds, which belong to the owners of
  those concerns. Protocol meaning lives in its protocol crate alone.
- **Validate only what is necessary.** fava2 verifies what the protocol requires (A7) and
  otherwise lets odd input through: a broken tag is ignored when read and kept when the event is
  edited ([Protocols](protocols.md)). It adds no limits of its own invention and no guards against
  the app that uses it.
- **Say what is.** Results report facts — a relay's EOSE, its answer to a publication and what it
  said, which relays are still connecting — and leave interpretation to the app
  ([fava-subscriptions](subscriptions.md), [fava-publications](publications.md)).
- **Nothing polls.** Owners wake dependants; timers exist only for deadlines, protocol timeouts
  and backoff (A6).
- **Local-first.** An app can publish offline; the event shows at once in every matching
  subscription, and delivery continues when signing, routing and relays allow
  ([fava-publications](publications.md)).
- **No compatibility.** No migrations, legacy decoders, compatibility aliases or version suffixes.
  A store opens what it created; it does not upgrade older files. No test asserts that an older
  layout is refused (A9).
- **No boilerplate on the app.** When an app, a router or a protocol crate needs extra code to
  follow a change, the primitive is fixed instead. Internal mechanisms do not reach app-facing
  code.
- **Plain names.** Names say what a thing is to its caller and use Nostr's own vocabulary (outbox,
  relay list, EOSE); invented jargon is not used. Public keys and private keys use hexadecimal
  text. `npub` names a Bech32-encoded public key; `nsec` names a Bech32-encoded private key.
  Internal typed keys and byte arrays retain their types; `fava-nip19` owns Bech32 conversion
  at the input and output boundary.
  Events are called events; `EventWithRelays` names an event together with the relays that accepted
  or showed it (A15).
- **Dead code is removed.** An API is not kept because a test uses it, and not removed because
  nothing in the repository calls it: an unused public API gets an e2e app that uses it
  ([E2E apps](e2e-apps.md)).

### Performance

The measure that matters most is multiplexing (A8). `crates/fava/tests/multiplexing.rs` measures
it as `fan_in`, `fan_out` and `observer_latency`; store speed and single-filter matching are
secondary ([Verification](verification.md)).

### Proof

fava2 is proved by apps. `fava-repl` (`examples/fava-repl`) and its showcases use only what an app
would use; a showcase that needs ceremony or a workaround shows a flaw in fava2, and fava2 is
fixed, not the showcase ([E2E apps](e2e-apps.md)).
