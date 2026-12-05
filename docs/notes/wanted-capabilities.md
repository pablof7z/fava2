# Wanted capabilities

What the user asked for, capability by capability, in their earlier attempts (NMP, May to July 2026; fava v1, August to September 2026) and in fava2. The quotes are theirs, verbatim, in time order. The "wants" line, the "applies to fava2" verdict and the "on master today" line are an agent's reading, not requirements; nothing here enters `docs/EXPLICIT_REQUIREMENTS.md` or `docs/specs/` until it is quoted there.

How to read it:

- Quotes about NMP or fava v1 concern code fava2 does not have. Only the intent carries over. The stamp names the session; NMP-era sessions are in the earlier repositories.
- **Applies to fava2**: `yes` (the intent holds as stated), `adapt` (the intent holds, the mechanism differs), `no` (not wanted now, or out of scope), each with the reason. `parked` marks what the user told fava2 not to build yet.
- **On master today**: checked against `master` (commit `40187b4`) by `git grep` over `crates/`, `examples/` and `docs/specs/`. "No crate: searched X, no hit" names the search that came back empty.
- The example, group and authentication availability notes were reconciled with the 2026-10-18
  cleanup. Other source snapshots below retain their original scope and date; this is not a new
  audit of every capability.
- Rules that cut across every capability come first. Each capability section below is bounded by them.

## Rules that cut across every capability

> swift polls for data in the app? why? I dont want polling! is that in how this thing is designed to work? I HATE polling

2026-05-17 21:36, Codex session `019e370d-f271-7020-959c-0d584afa8a17`.

> you seem to be writing very low-level code to make chirp work... the whole point of chirp is to prove things can be done simple because NMP takes care of all the complex logic... -- you need to identify where that very complex logic belongs or come up with a very sound explanation why it belongs to app-level.
>
> to me, right now, what you are doing is as if an operating system expected to implement a printer's printing protocol because it wants to be able to print images or if it had to understand how an SSD is to be used because it wants to write a file

2026-05-26 10:30, Codex session `019e6343-0242-78a3-9d2c-3be94630ecf0`.

> it means we have two ways of doing things right? a generic path and a typed path? once that is settled we no longer have two ways of doing things? (which directly goes against NMP rules)

2026-05-29 07:53, Claude Code session `cd331450-f93f-48d0-960e-3c73e927775e`.

> let me ask you this: 807, 808.
>
> You said the a word that triggers me. "Exception".
>
> Exceptions are almost always bad design coupling with things that shouldn't have any concern with other modules. I.e. a rule that we make an exception because .... reasons.
>
> So, what is this "NMPEngine.groupMessageIntent" ? because that sounds a lot like nip29 wording/concerns are leaking out of the nip29 crate; which would be a travesty

2026-07-26 01:20, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`.

> what I'm saying is that these massive things are doing a million responsibilities, mutating state all over the place, massively coupled, with all imperative programming everywhere, and breaking these into clearly defined interfaces with clear boundaries will highlight horrible unnecessary coupling, state ownership and all shit like that; it's not a matter of removing dependencies, it's a matter of clearly stating what owns state, what mutates it, where pure functions can live, and all shit like that

2026-08-16 12:25, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> ANYTHING THAT IS NOT WITHIN THE CONCERN OF FUCKING NIP29 IS OUT OF THE FUCKING CONCERN OF THIS FUCKING CRATE ARE YOU FUCKING INSANE?!?!? HOW IS THAT NOT FUCKING OBVIOUS!??!?!??!?!?!!

2026-08-24 13:38, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> absolute bias towards validating what is strictly necessary.
> 
> validating if an event has the right nostr signature is important for the protocol.
> validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them (i.e. if a kind:3 has tags [ ["p", "pubkey"], [ "chocolate is nice!" ], [ "p", "relay1.com" ], [ "p", "pubkey2" ] ] and content "I like fruit", if we need to read from the crate that implements support for follows (fava-follows) the list of pubkeys followed by that event we would see "pubkey", "pubkey2"; if we need to add a new puybkey3 we would write the event as-is, with all the stuff we don't understand or that is broken and just append the pubkey3 p-tag.

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

- Event-driven, never polled. Nothing waits on a timer or asks "is it there yet".
- The library owns the hard work; the app says what it wants ("give me events for this filter", "publish this"). An app never re-implements what the library should do.
- One way to do each thing. A generic path plus a typed path, or a second door for the same job, is a violation.
- A crate owns exactly its protocol concern and nothing else. No kind numbers, checks, limits or wording from another crate. Exceptions are treated as coupling.
- One owner for each mutable fact; state is not copied, and every other holder observes or derives.
- Validate what the protocol needs (the signature) and no more.

## Profiles

> what causes nmp to fetch a kind:0 because I see a ton of events in chirp, both the ios, and the tui, that don't seem to even try to retrieve the kind:0 of a pubkeys … to be clear: whenever ANYTHING renders on the screen something that would be a pubkey, there should be an attempt to load the kind:0 from the indexer relays and (when known) from the relays the pubkey publishes to … for example: if a note we show says "hey nostr:npub123" we should attempt to retrieve the kind:0 (and obviously the 10002 as well) of npub123 to change it to render "hey pablof7z" -- if/once we know the relays the pubkey publishes to we also ask it for the kind:0 there (in case the indexer relay has an old kind:0 event. …

2026-05-25 10:21, Claude Code session `86221d39-67d3-484d-8979-b91cf75a5a72`.

> the tokenizer shouldn't trigger the retrieval, instead the presentation later (swift, android, tui, etc) should say "hey, I want to render the name of the user, give me the name) which should trigger the whole flow the I outlined -- does that make sense?

2026-05-25 10:32, Claude Code session `86221d39-67d3-484d-8979-b91cf75a5a72`.

> nip05 like _@f7z.io are to be rendered and decoded as f7z.io … meaning, if I type somewhere a nip05 like "f7z.io" that would translate to _@f7z.io … and when rendering a _@f7z.io it should also render nicely

2026-05-25 14:55, Claude Code session `53838558-81bd-433d-a46d-d117ecebb361`.

> … there should NEVER be any spinner -- things should be rendered on a best-effort possible, if we don't have the data (yet?) we show something else, for example for a display name we might show the pubkey until the kind:0 arrives -- the app shouldn't show  "loading" it should just react to showing the right thing when the kind:0 becomes available …

2026-05-25 17:08, Claude Code session `53838558-81bd-433d-a46d-d117ecebb361`.

> NO event should trigger a kernel requesting the kind:0 of the author... EVER! That is ALWAYS the concern of the presentation layer to say "I need to render a kind:0 of a user"

2026-05-30 08:19, Claude Code session `6a951af3-7b08-4d8d-adfd-361609270d50`.

> why would we have two paths for the same thing? regardless of where it comes from, if we end up retriving information about the user it should just be a single codepath!
>
> Ideally the UI would say "I need the name" or "I need the avatar url" or "I need the name, avatar url" or whatever it needs to prevent just dumping a bunch of things that weren't requested (assuming there's a performance penalty to passing data down the wire.
>
> File this as a github issue.

2026-06-20 21:06, Claude Code session `5d8962de-ad0e-4456-b8dd-315638cf814b`.

**Wants:** any pubkey shown anywhere gets its name and avatar from kind 0, best-effort: the shortened npub until the profile arrives, never a spinner, never a fake name. The presentation layer declares interest ("I need the name of X"); no event, feed or tokenizer triggers the fetch. The library fetches from the indexer relays and from the relays the pubkey publishes to, works with nobody logged in, and serves only the fields asked for. One code path however the data arrives. NIP-05 (`f7z.io` means `_@f7z.io`) reads and renders plainly.

**Applies to fava2:** yes. It follows from live values and demand-driven subscriptions (Requested: the app says what it wants and the library does the rest).

**On master today:** no crate. Searched `Kind::Metadata|NIP-05|nip05|avatar` in `crates/`: hits are generic `Kind::Metadata` filters and tests in `fava-event-store`, `fava-subscriptions`, `fava-events`, `fava-relay`, `fava-publications`; no profile value, no NIP-05. A kind 0 can be read like any event through `fava-subscriptions`.

## Social graph (follows and web of trust)

> the goal from the start was to have a way to build a query where all the app has to say is "authors:[current-users-follows]" and nmp will take care of it all! -- just like the repl uses $follows -- this is supposed to be taken care of by nmp without appps having to know about fetching a kind:3, kind:10002, connecting to relays, adding the current user's pubkey to the authors filter, etc.

2026-05-19 08:14, Claude Code session `5d180e52-7c43-4a99-bfc4-769eb40dc03f`.

> review wot algorithms  and implement a wot crate so that we can easily benefit from sorting or hiding events based on wot -- for example if we're showing replies to an event, we might want to show first the people we're closest to (i.e. we follown as have a high WOT score) -- people that are muted by a lot of people and we don't ofllow have a negative WOT score ro something and we auto-hide them -- does applesauce have a wot library? does ndk? etc

2026-05-25 14:42, Codex session `019e5f7b-d46a-7312-b646-6657a6ca20b7`.

> is the kind:3 subscription of the current kept open and is reactive? … i.e. if I'm logged in chirp-tui in computer A and I'm following pubkey1, 2 and 3, and then on Primal, with the same user, I publish a new kind:3 following also pubkey4 -- will the kinds:3 event come in, react and make chirp-tui or any other clients recreate the subscription to include pubkey1, 2, 3 and 4? … It should -- this is the exact kind of reactivity that all NMP apps should get completely for free, completely without even knowing it's happening

2026-05-26 07:33, Claude Code session `64f3e239-c4c1-4c32-82de-458516b28418`.

> and very important: given the offline-first doctrine, even if the kind:3 couldn't be published anywhere, the "follow" even state change should be reflected immediately by the mere fact that the local cache stores the signed event -- once the user is back online or whatever, the unpublished events are supposed to go out, but the fact that the user signed an event, it doesn't matter if its published to relays or not, the state must be properly refleted automatically -- this shouldn't be happening explicitly, this functionality should be the result of proper architecture that makes events that go into the local cache reflect state JUST AS IF they had been published to relays -- again, make sure this is PROPERLY architecture using `codex exec` -- I was pretty sure this had already been implemented in this way so this might already be happening -- before writing ANY code -- explore and identify what's happening -- I want to discuss the write impleemntation approach before you change anything since this is all very core, low-level stuff of NMP

2026-06-19 12:22, Claude Code session `e6b44a84-8cfc-48b2-863a-58382398b5df`.

> no, this is all app-level fixes -- apps, like chirp, when they want a subscription based on the current user's followers should literally say something like "give me kinds x for the people the current user follows" -- not explicitly pass the list of cunrrent user's follows -- that way NMP can own the reactive updating of the list of follows -- i.e. if a new kind:3 from the user is signed in a different device, the kind:3 comes in through the regular flow (i.e. since "give me kinds x for the people the current user follows" opened a subscription for "who does the user follow?" a new kind:3 with an updated list of p-tags is retrieved, which recompiles the "who does the user follow?" part which reactively changes the shape of the "give me kinds x for the people the current user follows" without the app having to know anything or do anything explicit for this -- it all automagically happens.
>
> I literally already requested this behavior so many fucking times I'm sick of typing it -- is it really not captured anywhere in docs and in the behavior of nmp?
>
> launch a codex exec to help you identify state, behavior, and if this is buggy -- and I want some e2e test that captures if this actually happens so that if something fucks it up again the test suite catches it.

2026-06-19 13:03, Claude Code session `e6b44a84-8cfc-48b2-863a-58382398b5df`.

> yes blossom, no marmot, wot yes (ideally with the ability to just hook it to any query as a post-facto filter [i.e. filter without an authors filter and then filter by any given closure]), search yes …
>
> … event sorting by some criteria (i.e. "I'm going to filter to show a feed with people I interact with most often first, and then chrono") …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> I think we can skip the closure part if it makes things simpler -- it might be a YAGNI violation to deliver something else -- and I guess the app can just construct on top it's own sorting from the chronological one …

2026-07-11 07:12, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`. Answers the agent's proposed post-facto closure; it changes the "any given closure" wish of 04:59.

**Wants:** "authors: the current user's follows" as a reactive marker: the app never passes the list, and a new kind 3 from another device recompiles the filter with no app code. A follow shows in the app immediately from the signed event in the local cache, online or not. Web of trust ("wot yes") as a client-side filter or sort on any query, without NIP-85 at first; the closure form was dropped as YAGNI on 2026-07-11.

**Applies to fava2:** yes for follows; adapt for web of trust (wanted for NMP v2, not requested in fava2 yet).

**On master today:** `fava-follows`: NIP-02 follow lists as live values, `follows(&fava, authors)` follows every list change, `FollowList` follow/unfollow edits keep unknown tags, and an unsigned local list counts at once. Web of trust: no crate, searched `web.of.trust|wot|score` in `crates/`, no hit.

## Lists (NIP-51 and friends)

> the more I think about it the more I think that dropping a bunch of nip-related things that happen to be lists into nmp-nip51 crate is not the right way.
>
> For example, if I want to view/edit the 10009 kind, the nmp-nip29 crate should be sufficient; just because the kind is defined in nip51 doesn't mean that the conceptual concern is bounded to the nip51 crate -- thoughts?

2026-08-12 08:45, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> so there's a few primitives that compose into reading/editing a 10009 event, which obviously shouldn't live in nip29 crate, nip29 crate should just be able to very easily construct them in whatever API it exposes.
>
> 1. ALL replaceable events:
>
> a. all of them (kind 0, 3, 1xxxx, 3xxxx), I think, have some kind of "dont fuck it up in case we find that we were editing old data" -- kind:0 is a good example, if I edit my kind:0 because there's a typo in the name but we find out that actually the typo was already fixed in a version of the event we hadn't seen yet, then maybe "fixing the typo" actually destroys a bunch of other changes I had made somewhere else but, for whatever reason, hadn't made themselves into the app (i.e. editing the kind:0 while offline, for example).
>
> I believe this is already something that we protect against? not sure what's the mechanism on how the protection actually happens. Would like to know the $high-level.
>
> b. perhaps an API could 
>
> 2. many 1xxxx events allow for using encrypted payloads, for example, keep my list of muted people in the encrypted content) and, importantly, mixing them  (i.e. I might have some encrypted muted people and some public muted people). Perhaps the API semantic should be list.reset() (wipe it), list.add(item, encrypted=false), list.remove(item), list.save()
>
> for example an app might say: add pubkey x to my mute list: list = some_way_to_get_the_list(\<mute-kind>); list.add([ 'p', \<pubkey> ], encrypted=false); list.add([ 'p', \<pubkey2> ], encrypted=true); list.save()
>
> and that way we add one pubkey to be muted to the public part, another to the encrypted part and the .save() makes the change permanent (i.e. that's what signs it, etc).
>
> for nip29 the nip29 crate could use this stuff to construct its own api like: list = nmp::nip29.list(); list.add_group('groupid', ['relay', 'relay2']); list.add_relay('relay3'); list.save(); and then, without nip29 crate having to do anything, maybe when the app goes online it retrieves the user's 10009, sees that the user didn't have a current 10009 or that we had an older 10009 so it has the exact operations it needs to do (add one group, add one relay, to whatever state the 10009 it's on).
>
> few caveats:
>
> * existing events can be encrypted using nip04 or nip44 -- I believe both are supported; we should default to supporting both and upgrading any event we find into nip44 (i.e. if we find an old event that has nip04 encryption, when the user .save()s it it uses nip44 encryption).
> * encrypting event payloads is, on its own, a recurring primitive that goes beyond "lists" and should be a reusable primitive (i.e. nip-60 and nip-61 also uses it outside the context of lists).
>
>
> the same primitive should be what following/unfollowing is baked on?
>
> followList = whatever_I_use_to_get_the_follow_list
> followList.follow(\<pubkey>, encrypted=true) /// I actually don't remembmer if kind:3 supports encryption or not, check; if it doesn't, don't add it).
> followList.save()
>
>
> which makes the followlist automatically support action-based item addition/removal, meaning, even if we go online later and find that there's a newer version of the kind:3, we would  not publish our version (which would destroy state published somewhere else while we were offline), it would just add the atomic edits.
>
> Obviously, while the app is offline, if I tap "follow", the kind:3 that the app sees (while offline) is the current kind:3 with the new followed person, for the entire app that kind:3 with the new followed pubkey is the best version of that event, it just happens to be that, once we go online we find a newer one, we apply our new followed person to whatever state is there and then publish and that newer state is what the app immediately sees.
>
> To illustrate even further. Say I follow 5 people and I'm looking at a feed that's LiveQuery(kinds:[30023], authors: [\<LiveQuery(kinds:[3], authors:[$currentPubkey])>])
>
> then, while offline I follow someone new in the app, the local kind:3 adds a 6th pubkey and hence the feed of 30023 automatically recomputes and shows me events of all 6 authors.
>
> In an online computer I follow 3 more people and unfollow one of the people that was in my follow list, and 5 hours later I go online on my nmp app, the kind:3 that was pending publishing goes out to publish and it finds the newer kind:3 it didn't know about, fetches that state, applies teh new follow() on the new pubkey and the 30023 feed immediately represents the new authors state of the complete follow list, including the removal of the people I unfollowed, the new people I followed in the online computer and the one pubkey I followed in the nmp app while it was offline.
>
> (obviously there's nothing SPECIAL about the kind:3, all this functionality must be provided by the underlying primitives, the follow/unfollow stuff just inherits it for free).
>
> I'm using "save()" as stand-in, I don't know if that should be publish() or something else; all of this is just pseudocode, use your own judgement, don't overfit to my pseudocode.

2026-08-12 09:35, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> ok, this is exactly why I asked you for the nip51 examples. ALL of those are WRONG. NONE of those belong in nip51. NIP-51, as it stands, is a dumping ground of completely unrealted concepts (mute list, followsets, bookmarks, pinned events) and all they have in common is that the semantics are the same.
>
> ALL those examples should be independent crates, whenever we want to support them, that provide that functionality like nmp-bookmarks, nmp-followset, nmp-mutes, etc, etc

2026-08-12 10:20, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> "Kind 10009 belongs to NIP-51, not this crate"
>
>
> NO! bullshit! there MUST NOT BE A NIP-51 CRATE

2026-08-24 13:43, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

**Wants:** each list concept is its own crate, owned by whoever consumes it (bookmarks, follow sets, mutes, the group list 10009 beside NIP-29); there is no NIP-51 crate. One shared edit primitive underneath: add and remove items, public or encrypted, decoding NIP-04 or NIP-44 and saving NIP-44, edits that apply to a newer version found later instead of replacing it.

**Applies to fava2:** adapt. One crate per concept holds. The shared edit primitive is `fava-nip51` (asked for on 2026-11-02, designed in [fava-nip51](../specs/nip51.md)); it owns no kind, so 10009 stays with simple groups. The encrypted half builds on signer encryption, asked for on 2026-11-02 ([fava-signer](../specs/signer.md) A11–A14).

**Current availability (updated 2026-12-05):** `fava-simple-groups` provides NIP-29 group
operations and saved-group lists (`10009`) on top of `fava-nip51` ([Protocols](../specs/protocols.md)).
Bookmarks and mutes remain absent. Edits that rebase onto a newer list remain separate from the
chosen-record edit demonstrated by `replaceable-update`.

## Mutes and blocks

> review wot algorithms  and implement a wot crate so that we can easily benefit from sorting or hiding events based on wot -- for example if we're showing replies to an event, we might want to show first the people we're closest to (i.e. we follown as have a high WOT score) -- people that are muted by a lot of people and we don't ofllow have a negative WOT score ro something and we auto-hide them -- does applesauce have a wot library? does ndk? etc

2026-05-25 14:42, Codex session `019e5f7b-d46a-7312-b646-6657a6ca20b7`.

> there are a bunch of important kinds that we should subscribe to at login and keep the subscription open … kinds = 0, 3, 10002, 10000, 10006. … it should be possible for apps to override this, but we default to those -- that way we always have the latest kind:0 of the user, their latest follow list, their preferred relays, mute list and blocked relay list (we don't autoconnect to blocked relay list through outbox to prevent connecting to maliscious relays)

2026-05-26 07:38, Claude Code session `64f3e239-c4c1-4c32-82de-458516b28418`.

> …
> 1. #964 — Do only the WoT/NIP-51 mute consolidation slice. Avoid NIP-94/NIP-96 media work.
>   2. #1004 — Indexer-republish follow-up triage: verify whether anything still has product demand, then close or split. --- This asks whether this has product demand -- Yes, I want it!
> …

2026-06-28 07:22, Claude Code session `f8a28ec2-1caf-4b06-a687-07dcb466ca6d`.

> 1. what happens if one of the tagged pubkeysh as 1000 relays in their inbox relay list? will we try to write to all of them? we shouldn't -> we should select max 2, prioritizing the relays that we are already connected or that we will have to connect to; not sure what's the right insertion point for this, probably on the way back from resolve_outbox to whatever will use that will decide what to do with the data, basically we want to say something like "we need to publish this event for this pubkey x in two of their relays, their relays are a, b, c, d and e" and perhaps we just published that same event on relay "b" because pubkey 2 ALSO had that relay there, so perhaps we try "a", but then we see that "a" is not actually connecting so we try "c" -- I don't know, this is pretty complex, so I leave it to you; this is not critical either, but we certainly shouldn't just publish to ALL the relays a 10002 event instructs us to because then we would make NMP apps very easily DoSed.
>
> 2. what happens if the user has blacklisted relay "a" in their relay blacklist nip-51 list -- even if pubkey 1 has that relay we shouldn't consider it -- but not even because the resolve_outbox should know about blacklisted relays, but whatever actually round robins publishing to relays could receive from the "connect to this relay" code that executes connections to ANY relay for ANY reason and we gate there and refuse with "blacklisted relay, won't connect" -- also, food for thought, not something we need to address right away, but something to consider (and by consider I mean, let's send a subagent to check these things and see what we need to do, at the very least, we need to file a gh issue to not forget about this capturing all the nuance)

2026-08-11 18:07, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`.

**Wants:** a mute list (kind 10000) and a blocked-relay list (10006) kept live from login; a pubkey many people mute and the user does not follow is hidden; muted people leave a feed as soon as the list changes; a blocked relay is never connected to, even if a follow's relay list names it.

**Applies to fava2:** adapt. A mutes crate of its own, plus a routing check for blocked relays. Nothing requested in fava2 yet.

**On master today:** no crate. Searched `Kind::MuteList|10006|Kind::Custom\(10000\)` in `crates/`, no hit; searched `blocked` in the router and routing crates, no hit.

## Reactions

> no, this is something we definitely want to provide as part of NMP in some way, most apps end up requiring to know stuff like "give me the likes" or "generate a reply event to this other event" -- if we leave that to each app they'll end up with a lot of boilerplate

2026-05-18 07:07, Claude Code session `590ca0cd-3665-42f5-96ab-3ea035a79d67`.

> reactions are not part of nip01 -- they are a different nip -- so why are we dropping that stuff on nmp-nip01?

2026-06-18 21:43, Codex session `019edc92-b628-7ce1-be8a-c3d1013f2969`.

> rmp-relations sounds like a terrible idea -- all we should have is some way of counting arbitrary filters and then an app can say "in this thing I need a reactive count of all kinds:[1111], "#a":[\<article-coordinate>]" -- file this as a gh issue
> …

2026-06-28 10:38, Claude Code session `22382511-5120-4553-b3b7-140fa9e55678`.

> this is all wrong -- this is so wrong -- this is terrible design
>
> the thing that wants to show the fucking reply count should just say "give me replies"
>
> no "buckets", I don't even think this shit nmp-relations bullshit should even exist -- what happens when the app creates 40 different "relationship" concepts, for example a bookmark of a certain type, or a mute, or whatever the fuck might be! Are you going to add 50 fucking properties to your shit EventRelationSummary???!?!?! This is such insanely bad design! you are trying to put scaffolding around something that is as fucking simple as "give me reactions to this event" and let the fucking thing that know what a fucking reaction tagging looks like deal with this shit!

2026-06-30 07:36, Codex session `019f174d-3648-7021-a77d-615bdcb61071`.

> this is obviously nonsensical, right? https://github.com/pablof7z/nmp/issues/155 why would nip-25 have too many requirements? is a fairly straightforward eventbuilder, right?

2026-07-29 13:26, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> "Reacting inside a NIP-29 group breaks." => THAT'S TRUE -> WE NEED THESE EVENTS TO ALSO PROVIDE A NON-BATTERIES-INCLUDED-WE-WILL-PUBLISH-FOR-YOU. The publish function should be just a nice wrapper on the primitive that only constructs the event and returns it.

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

**Wants:** a reactions crate that builds the NIP-25 event and reads reactions ("give me the reactions to this event"), composing with the same publish door as any event; counting reactions is deferred: the user wants no counting support yet (2026-10-22); no reaction code inside NIP-01 or any other crate; a group reaction just takes the group's `h` tag through the group crate.

**Applies to fava2:** yes.

**On master today:** no crate. Searched `Kind::Reaction|nip25` in `crates/`: only generic kind use in the store and tests. No count primitive exists anywhere (removed 2026-10-22).

## Threads and replies

> podcast comments are NIP-22 actually, they should be able to support the same type of threading just naturally without the app knowing whether its using NIP-10 or NIP-22

2026-05-18 10:43, Claude Code session `423f3c56-7275-4e62-998e-e8f37be564da`.

> nip23parentresolver? why would an event being kind:30023 require a different crate? will each number require its own crate? thats ridiculous. NIP-23 and any non-kind:1 reply is just a nip-22 (kind:1111) event. …

2026-05-27 12:45, Claude Code session `9e632bcb-fecc-4cda-a228-9a09e8db07ed`.

> nip-10 is not specific to kind:1!!!!

2026-06-03 09:42, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`.

> I still don't get it -- why is it needed? what does "session" even mean in this context? this sounds completely unnecessary bullshit to me
>
> open_replies is literally sending to the kernel a "give me REQs for kinds: [x] (1 or 1111 depending on the source event), "#e"/"#a" (depending on the source event)"
>
> why "session"? why is this not just a fucking query

2026-06-30 07:58, Codex session `019f177c-e16c-7f13-9deb-a9206ab23bcb`.

> which would mean all apps must know how a reply is constructed... wrong...

2026-06-30 08:16, Codex session `019f177c-e16c-7f13-9deb-a9206ab23bcb`.

> btw, tagging events should be a primitive that the eventbuilder provides, so that Nmp can provide proper tagging, like "a" tagging, "e" tagging, tagging the "p" author of the previous event, leaving relay hints; all that stuff shouldn't be up to each app to figure out -- do we already support that? if we don't; we need to create a gh issue to handle the ergonomics of that properly

2026-07-29 13:27, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

**Wants:** replying, tagging (`e`, `a`, `p`, relay hints) and reading replies are a builder and a query, not a session: NIP-10 versus NIP-22 is chosen by the library from the target event, and the app never knows. Replies to any non-kind-1 event are kind 1111. No per-kind resolver crates.

**Applies to fava2:** yes, through the event builder and live queries.

**On master today (updated 2026-12-05):** `fava-event-builder` owns semantic tagging
(`tag_pubkey`, `tag_event`), `EventBuilder::reply(&Event)` (NIP-10 for kind 1, NIP-22 kind 1111
otherwise), `EventBuilder::repost(&Event)` (NIP-18 kind 6 for kind 1, kind 16 otherwise), thread
reading (`ThreadTarget`, `thread_root`, `thread_parent`), and `reply_filter(&Event) -> FilterSnapshot`,
which converts into `fava::Filter` via `Filter::from(reply_filter(&target))` for
`fava.subscribe(...)` and `fava.query(...)` ([fava-event-builder](../specs/event-builder.md)
A8–A14, A27–A29). Automatic relay
hints on `fava-event-builder` remain an open owner call (A11). No per-kind resolver crate.

## Feeds and timelines

> feed item should only have the event to be displayed on the feed (i.e. if its in the feed because a pubkey we follow reposted a pubkey we don't follow's event, the pubkey we don't follow's even is what goes in the feed item), we don't need to repeat the id, kind, created_at, etc (all that's is already in the event itself!), it should probably have some indication of which event(s) made it show up in the feed (for example if we follow pubkey1 and its being shown because pubkey1 reposted it we want to show pubkey2's event with a "reposted by pubkey1" in an application)
>
> kill timeline item
>
>

2026-06-03 11:47, Claude Code session `cf071d35-ee9b-4a1f-a3b8-885c651e8cce`.

> ok, that design is completely incorrect -- the kind:1/6 is incorrect
>
> there should be ONE way for apps to say "I want to render a feed of kinds x"
>
> kind:6 or 16 (reposts) come for free with it.
>
> Chirp should say "I want to render a feed of kinds:1 from the perspective of X" where X is "pubkey's A follows" or "pubkey's A WoT" (or any other pluggable filtering/sorting function the app might decide) or "relay's A+B+C"
>
> a "kind:1" shouldn't be on the nmp kernel; it should be at the app level
>
> and olas should just say the same "I want a kind:20 feed from the perspetive of X"
>
> explain to me the design space and the changes this implies -- this is important -- I said it a million times already but the app shouldn't say "these are my follows", it should say "whoever are the current user's followers" in a reactive manner (if the user follows someone else in a different app, the nmp-based app sees the kind:3 coming in and reconstructs the filter to receive kinds:X from the person that is now being followed"
>
> research the codebase profoundly -- use multiple agents -- I seriously want to get this right once and for all

2026-06-19 20:13, Codex session `019ee178-1236-7913-a1e2-b49605f895a5`.

> kind 16 = kind:6 for non-kind-1 events (for example reposting a 30023 event is supposed to be kind:16)
>
> I think perspective changes should reset the window (i.e. if I block someone events from that person should immediately be removed from my feed)
>
> replacements/mutes/blocks/deletes should be auto-applied by nmp-core or nmp-feed (whatever is the right place)
>
> "Does a perspective produce acquisition, admission, ranking, or all three?" => not sure -- what do you think?
>
> "What is canonical feed item identity" => I think it should be the target event id. For example, if I follow pubkey 1 and pubkey 2, pubkey1 posts event1, pubkey2 later reposts event1 => that's the same event in my feed, but it should be sorted (if sorting chronologically) higher because pubkey2's repost makes the created_at of the event1 in the feed by sorted by pubkey2's repost created_at (obviously when we render it in the feed we'd show the event1's created_at -- only the sorting chrnological position takes into account the source/wrapper event (the event that makes the event1 be in that position in the feed). ---- revise my thinking, feel free to push back if this is not an inspiring or best design
>
> "Can relay-set feeds use existing seams?" => I don't know -- but we need that functionality, obviously.
>
> "Which feed shapes are first-class:" => not sure, but if one is first-class citizen over the others is because we are not at the right level of abstraction -- it should be indiferent to the work we're doing the relay set, whether it's a tag/search, or how it's being displayed on the UI.

2026-06-19 21:40, Codex session `019ee178-1236-7913-a1e2-b49605f895a5`.

> nmp.feed.home shouldn't exist! that was at the core of what I said initially when we started working on this file that specifically as a gh issue -- anything like that is a total smell!

2026-07-01 12:21, Codex session `019f1c9f-048f-7613-bf1a-c63fb46bd780`.

> and to be honest, in a way, nip-18 reposts are kinda the same; we cought an event that matched what we asked for ("kind 9999 published by an author in `authors` or whatever filter it is) and, instead of showing the repost (kind 6 or 16, whatever) we actually show a *different* event (what was actually rendered) -- so in a way this is two instances of the same type of indirection; and perhaps none of them should actually live on NMP but apps should have a very simple of way of saying "ah, I want to render event X, whether that is because we got it from nmp-feed or because we got a *pointer* that we want to translate to some otehr event. It really is the same nature, isn't it?

2026-07-08 14:00, Claude Code session `b27e1870-72fa-4315-b66c-dd5a2e61a6fe`.

> let's take a step back and design; how would an app show only the root events on a feed -- let's think of the high-level of how that would work?
>
> The app starts with a simple primitive, for example it says "I want to show a feed of all the 30023 events that the people the user follows has commented on ({ kinds:[1111], "#K": ["30023"], authors: [\<people-I-follow>] } UNION the 30023 authored by the people the user follows ({kinds:[30023], authors:[follows]}) UNION the 30023 *reposted* by the people the user follows ({kinds:[16], "#k": ["30023"], authors:[follows]}) --- and all of these would be rendered on the feed of the app as the 30023 events (without duplicates, obviously).
>
> This is just three different filters; but an app could have 5 or 10, so it should be additive in some way I guess.
>
> let's really think about it -- what's the feed construction the app needs to do to show that?
>
> Let's have a background opus agent investigate/design/recommend what that would look like and what that ideally (in case it's very rough around the edges now) would look like in a *generic* way -- i.e. we don't want opus to design something that works for this -- we want to find the right API surface of NMP to be flexible and robust enough to reliably construct feeds that are a composite of things like this.

2026-07-08 15:03, Claude Code session `b27e1870-72fa-4315-b66c-dd5a2e61a6fe`.

**Wants:** one way to say "a feed of kinds X from the perspective of Y" (a pubkey's follows, its web of trust, a list, a set of relays), kind-agnostic, reposts included for free; a feed is a union of filters; the feed item is the displayed event plus why it is there; a perspective change resets the window; how a reply badge or a repost renders is the app's choice; no `home` feed baked into the core.

**Applies to fava2:** adapt. The composition and the perspective idea hold; the shape is open (his words: "not sure").

**Current availability (2026-10-18):** no dedicated feed crate. fava-observations supplies filtered live
records; the query/routing explorer demonstrates live author and follow inputs. The obsolete
group-dependent `reactive-feed` executable is removed. Update (2026-10-30): `fava-feed` merges several sources into one ordered list with per-relay older pages (see docs/specs/feed.md); perspectives, repost items and non-chronological order stay the app's.

## Articles and content rendering

> ~/src/hl/app supports rendering highlights inside the markdown somehow (NIP-84 highlights) -- ideally the content parsing engine we have can make that relatively easy -- the idea is to show on events that have a highligjht (typically nip-23 articles, but not necessarily only that) do a medium-like \<mark> style thing on the content that was highlighted
>
> not something to be done now but at some point we should support it

2026-05-18 07:24, Claude Code session `8bf75c78-7949-4fc2-a5af-85d70cfd568f`.

> what we want to avoid is having different code that renders content and then embedded event's content -- there are literally thousands of kinds, so we want to use the same rendering engine to render the content on a per kind basis, and embedded events should probably render as some widget that can be inlined in another event's renderer.
>
> Do you understand what I mean?

2026-05-26 10:08, Claude Code session `1572547f-2b2d-49fb-a383-e95ca25d0bc3`.

> this is a new implementation! jesus christ -- please -- take a step back and reflect on what is the RIGHT architecture.
>
> The goal is simple.
>
> A content renderer renders a nostr content that includes some type of inlined entity, like "read nostr:nevent1...." -- the content renderer should render the component that decides what to do with that nostr entity, we want to wire it into a component that does a oneshot fetch of that nostr entity from nmp, whenever the thing comes back it checks what kind it is and uses a specialized or a fallback renderer, for example if the bech32 turns out to be a 30023 article we render a medium-like component with the title, author (which itself would be the already existign nostr author that renders a pubkey's using the kind:0, etc), if the event is a kind:1 it renders a kind:1 card, if its something else it might render somethign special too.
>
> Please, do a PROPER research, and come up with a PROPER way of doing this, not a hack; for apps that use these components it MUST feel like magic is just happening, just because things are wired properly, not because we introduce new glue logic duplicating responsibilities. Run a research, then run an opus agent to review the approach you've determined, must work with the TUI components, with swift, kotlin, etc...

2026-05-26 14:45, Claude Code session `4c13e29d-f400-41a9-8cdb-bdf9e12dbc32`.

> content rendering is not so easy -- it's actually insanely complex... and endless
>
> "hello nostr:npub1... read my article nostr:naddr1... and buy my nip-99 product nostr:naddr1.... and also check out this cool kind:1 nostr:nevent1... and this kind:20 photo nostr:nevent1...."
>
> it's insanely hard and I don't want every fucking single app I build to have to rebuild this every single time and implement renderers for medium-like articles for nip-23 articles, product viewers for nip-99 and a literal endless amount of renderers for different kinds! You are handwaving something that is incredibly important

2026-07-12 15:56, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`.

> but event fetching would be just the normal NMP, right? why do we need to prove cache hits, relay results, replacements, and stuff like that -- all we're doing is telling to NMP "I need to retrieve whatever is nevent1... or naddr1..., npub1, nprofile1... and let NMP deal with relay hints in the bech32, outbox, cache, replaceable versions coming out of order, deleted events, etc -- we'd just render whatever is right but not encoding anything determining what is right in all this, right? I mean, these all things that NMP already has to do, like if it serves as the naddr1 something it has on the cache but then it sees there's something newer coming on the wire it'd would just replace in the reactive livequery the new version -- correct?
>
> another thing.
>
> nostr contents comes in different flavors; most uses plain text, some uses markdown, like 30023 events, some uses asciidoc or djot, like 30818 (wiki)
>
> do we need to take anything into account wrt this in this design or how to render the content is exclusively an app concern? and if it's an app concern how does the app actually embed the, for example, mention component, or hashtag component inline in the text?
>
> another question: content rendering ideally should be able to render inlined highlights; for example if I'm rendering a kind:1 or a kind:30023 that has a nip-84 highlight and I'm on a reading app I might want to do the equivalent of \<mark>ing the highlight inline the article with some rich component; or I might want to allow my users to select some text in the article, or on the kind:1 or the kind:30818 and create a highlight event.
>
> how would that work? how does an app do that? who owns the responsibility to provide that functionality? what's the right scope?

2026-07-12 18:06, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`.

> let's focus on building in the repo:
>
> Avatar
> Name
> the whole content rendering engine including inlineable components that can be any component like mention, generic-event-chrome (i.e. a card chrome that shows author+name, time, nostr content), article card mention (1. article card portrait, one article card medium-like; both including reading time, image, title, summary)
>
> some more kind-specific components:
>
> * user card (like for showing featured users or something like that)
> * reaction buttons (multiple!)
>
>
> I beg of you -- actually look at the /Users/pablofernandez/Work/NDK-nhlteu/svelte/registry components for inspiration; for example reaction button has different implementations, mention component has different implementations -- this is the kind of thing I would like to see if possible
>
> And once you are done and verify that that shit works integrate it so chat previews don't render the bech32 but render the resolved name, etc
>
> please don't fuck up again

2026-07-12 21:04, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`.

**Wants:** long-form (kind 30023) is just a kind: a typed builder for writing it, and, for reading, one content engine that renders any kind, with embedded events as inlinable widgets that fetch themselves from a bech32 in the text. Highlights (NIP-84) show inline. Markdown, plain text and asciidoc are content flavors, not separate systems.

**Applies to fava2:** adapt. Typed builders (an "article" builder) are in his fava2 spec ideas; rendering is a UI concern and out of scope for the library.

**On master today:** no crate. Searched `highlight|markdown|30023|LongForm` in `crates/`: `fava-event-store/tests/bench.rs` and one test in `fava-publications`. `docs/specs/protocols.md` records the typed-builder idea.

## Direct messages

> indexer "never a content relay" unless someone (probably incorrectly, but whatever) has it in their relay list
> Yes, DM relays must be set or no DMs for that pubkey
>
> proceed

2026-05-18 14:34, Claude Code session `bbafe8a2-8814-4625-83b6-6af3d4ec0412`.

> I said like six billion fucking times that chirp ONLY USES the marmot shit, but its fucking supposed to be part of fucking NMP!!!!

2026-05-19 12:36, Claude Code session `fe79b2c4-3f04-4fc9-8dde-08f19a3190b4`.

> yes blossom, no marmot, wot yes (ideally with the ability to just hook it to any query as a post-facto filter [i.e. filter without an authors filter and then filter by any given closure]), search yes …
>
> … event sorting by some criteria (i.e. "I'm going to filter to show a feed with people I interact with most often first, and then chrono") …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> … wallet/zaps/nutzaps EXPLICITLY not until v2 is complete and totally done and proven. Same for DMs. …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> to be even more clear:
>
> the app should be able to say "publish this event" and it would default to using outbox. "publish this dm" and it would use nip17 routing, without the app having to say which are the nip17 relays that should be used -> the nip17 crate provides the relays that need to be used for communication between two pubkeys. "publish this wiki" and nmp-wiki would provide an overridable relay that respects the underlying user's wishes. "publish this kind:1 to this nip29 group" and the nmp-nip29 crate would route to which group (h tag and relays) it belongs to. Or the app might say "publish this event to this exact relay I'm giving you". It just might be, for example, that the user sees a cool event from someone they follow and they right click in their app and decide to publish that exact signed event, as-is (i.e. signed by the user they follow) to their own personal archive relay.

2026-07-28 20:23, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> I don't understand your warning about "no linked crate → no DMs," -- are you saying that an app could hand roll their own giftwrap and yolo it? Yes, of course! preventing that would require making nmp impossible to work with! if a developer wants to shoot themselves on the foot we need to let them do that, we can provide guardrails, but at a certain point we'd be introducing more harm by adding restrictions than not. …
>
> … Yes, of course I didn't mean that nip17 should introduce a separate querying approach, parallel to the existing querying system! I meant that any routing crate should use the querying system to retrieve the data they need! …

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

**Wants:** DMs (NIP-17 over NIP-44 and NIP-59) live in a crate that owns its own relay routing (the recipient's 10050 relays); no DM relay list means no DM. Any routing crate uses the same query system, no second one. A developer may still hand-roll a gift wrap. Marmot/MLS was wanted inside NMP in May, then answered "no marmot" on 2026-07-11. DMs, wallet and zaps wait for v2 to be done.

**Applies to fava2:** parked for now (his 2026-07-11 words); the routing-by-crate idea is already in the specs.

**On master today:** no crate. Searched `nip44|nip04|encrypt|decrypt|gift` in `crates/`, no hit. NIP-17 appears only as a routing idea in `docs/specs/routing.md` and `protocols.md`.

## Groups (NIP-29)

> ok, fix all that -- just to be clear about nip-29 --- ANY event can be within a nip-29 group, all it needs its an h tag. …

2026-05-23 21:42, Claude Code session `1670fcb8-f275-498c-975b-8bd912331ded`.

> that's fucking retarded! NO! nmp.nip29 MUST have a SINGLE function to publish ANY event! it doesn't know ANYTHING about how other kinds' replies are published, it doesn't know ANYTHING about concerns of other crates -- all nip29 crate understands is concerns of nip29 -- group creation, group mgmt, group discovery, and all group* things, it doesn't know "generate a reaction to event x" or "publish a reply to event y"
>
> Do you fucking udnerstand?!
>
> registerGroupChat should not register to any fucking kinds! I said this so many times already! nip29 doesn't understand ANY kind other than the nip29 kinds (3000[1,2,3], 90xx, etc)

2026-06-28 08:14, Claude Code session `d9be7578-af06-4047-a00f-92ab4fa1189d`.

> about nip29: sure, at the gate level, but for the app this needs to happen automatically; i.e. the app shouldn't say "publish to group x, relay y", it should create a "group" object like we've seen before and group.publish(event_builder_stuff) would take care of adding the h and publishing to the correct relay. …

2026-07-28 21:19, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> yeah, one thing though; I want to be able to provide multiple relays as part of a single group, since a group can, sharing the same h group id, be present in two relays.
>
> makes sense? show me some code and lmk if there are any implications to this

2026-07-29 11:00, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> can't the crate provide like a demand filter or something like: engine.observe(nip29::discover(... some conditions ...)
>
> the reason I ask this is that we made composable queries very much for this kind of case, for example a normal approach would be "give me all nip29 groups where I'm a member of" which translates to kinds:[39000,39001,39002], "#d": [ \< { kinds:[39001], "#p": [$currentPubkey] } > ] or "give me all nip29 groups where a user I follow is an admin:
>
>  kinds:[39000,39001,39002], "#d": [ \< { kinds:[39001], "#p": [ \< { kinds:[3], authors: [$currentPubkey] } > ] } > ]

2026-07-29 11:48, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> that's a broken design then -- an event should be able to exist in multiple groups -- how could the dsl/api/architecture support that? $high-level

2026-08-26 12:06, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`.

**Wants:** any event can be inside a group; it only needs an `h` tag. The group crate knows only NIP-29 kinds (group create, admin, discovery) and offers one publish ("publish this event into group X"); it adds the tag and picks the relay. A group can be on several relays, an event in several groups, and discovery is a normal composable query ("groups I am a member of", "groups saved by people I follow").

**Applies to fava2:** yes. NIP-29 support is wanted for its own sake.

**Current availability (2026-10-18):** the NIP-29 implementation is absent. Its obsolete
`simple-groups` executable is removed instead of being kept as a broken shell. Group creation,
state, saved groups and several relays per group remain required capabilities; this cleanup does
not deliver them.

## Zaps and NWC

> chirpt tui shouldn't know about lnurl... an app should just say "zap this event with this amount and with this message" -- that's it... whart happens when we support other zapping protocolos like NIP-61? scope concerns appropriately! an app shouldn't need to know about this stuff!

2026-05-26 10:32, Claude Code session `95156e27-58fe-4e26-9530-1778033c4559`.

> move any zap work to post-v1 -- update product specs about this -- whatever we have is ok, but we don't need it right now.…

2026-06-11 21:19, Claude Code session `da6b1d73-e1c8-4765-8ac7-056aa90fc154`.

> "global zap aggregate" is not even just premature, its a bad design that shouldn't exist

2026-06-26 08:20, Codex session `019f005e-9925-7d42-a496-2c89e1fa2a96`.

> I don't want zaps in v1, I dont want nwc in v1 -- and I don't want NIP-96 support ever (not planned, only blossom) -- you didn't mention blossom on your list -- isnt that supported? if it is, what else did you not mention

2026-06-28 10:29, Claude Code session `22382511-5120-4553-b3b7-140fa9e55678`.

> NWC is per-account

2026-07-04 09:55, Claude Code session `6116826c-386f-448a-804a-f86223939bad`.

> … wallet/zaps/nutzaps EXPLICITLY not until v2 is complete and totally done and proven. Same for DMs. …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

**Wants:** the app says "zap this event, amount, message"; the library does the LNURL, the zap request and the receipt, and later other zap protocols. NWC is per account. No global zap aggregate. Zaps and NWC left v1 (2026-06-11, 2026-06-28) and wait until v2 is proven.

**Applies to fava2:** parked. The boundary (app names intent, crate owns protocol) holds if it returns.

**On master today:** no crate. Searched `zap|Zap|nwc|nip57` in `crates/`: only `fava-events/tests/support/workload.rs` (a `ZapReceipt` kind in a test workload).

## Cashu wallet and nutzaps

> … * nutzap support (nip60/61) …

2026-05-23 14:32, Claude Code session `9fc44c34-8e49-4959-91b3-714d4722ac3d`.

> dedicate an opus agent to spec out a wallet product MVP -- it should be possible (and you should test it in that way) to have two different pubkeys, create their wallets (use testnut.cashu.space mint for value-less cashu that auto-settles on deposit) and have them nutzap each other.
>
> this is the very bare minimum of the app, and it should be on a new repo ../nutsack (name of the wallet is nutsack)
>
> read /Users/pablofernandez/Work/Nutsack-iOS-dw5r6v/README.md for an old version of this product (which should guide you)
>
> For now this will be a TUI only -- but we will end up building the ios/android/web counterparts when the time comes -- for now I want you to spec out that nutsack product as a PoC that the nip-60 integration works.
>
> also probably worth adding as an NMP issue that we want to support the cashu mint discovery nip (iirc 87 or 88 nip) so that nutsack can benefit from that.

2026-07-03 10:41, Claude Code session `91a86fdf-624c-446e-9b38-0fb02085121f`.

> why does it need the same mint? just pay through lightning!! NMP should get a quote from the target mint and melt from the mint with a balance to pay for it!
>
> ~/Work/NDK-*/wallet does this (send a sonnet agent to research it if you need)

2026-07-04 09:15, Claude Code session `91a86fdf-624c-446e-9b38-0fb02085121f`.

> nutsack's code shouldn't have to concern itself with cross_mint_transfer -- an NMP app should say "pay X" and the wallet pays, whether its from the intra or cross mint should be rather irrelevant to the app (although we do want the app (and nutsack should) be able to display from/to mints that were used and fees that were paid (if any)

2026-07-04 10:44, Claude Code session `91a86fdf-624c-446e-9b38-0fb02085121f`.

> yes, work on 3010:
>
> 1. once a mint has been tried we should try the next available mint -- no need to hardcode whether a mint is fake or not, etc
> 2. yes, obviously if we don't yet have a 10019 for the recipient we should try to get it instead of failing because we didn't try -- all this should just work from the perspective of the app

2026-07-04 12:07, Claude Code session `91a86fdf-624c-446e-9b38-0fb02085121f`.

> … wallet/zaps/nutzaps EXPLICITLY not until v2 is complete and totally done and proven. Same for DMs. …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

**Wants:** NIP-60 wallet and NIP-61 nutzaps: two pubkeys create wallets on a test mint and nutzap each other. The app says "pay X"; the wallet chooses same-mint or cross-mint (quote and melt), tries the next mint after a failure, and looks up the recipient's 10019 by itself. Mint discovery by NIP.

**Applies to fava2:** parked (wallet, zaps and nutzaps not until v2 is complete).

**On master today:** no crate. Searched `cashu|nutzap|nip60|nip61|lnurl` in `crates/` and `examples/`, no hit.

## Media and Blossom

> it would be better if NMP ships something more idiomatic for blossom uploads -- don't you think?

2026-06-03 22:20, Claude Code session `83b5dae5-d3f4-4f4d-b12f-9d04d17c9139`.

> blossom is not post-v1 -- it's part of v1 -- and you need to merge the two external prs too

2026-06-14 18:01, Claude Code session `2e5449b9-15e0-4d80-98a7-5281bda701d6`.

> I don't want zaps in v1, I dont want nwc in v1 -- and I don't want NIP-96 support ever (not planned, only blossom) -- you didn't mention blossom on your list -- isnt that supported? if it is, what else did you not mention

2026-06-28 10:29, Claude Code session `22382511-5120-4553-b3b7-140fa9e55678`.

> yes blossom, no marmot, wot yes …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> I imagine using something like nip29.publish(articleEvent) or const photo = Nip68.buildPhoto(); const blossom = Blossom.upload('./file.png'); photo.url = blossom.url;  nip29.publish(photo);

2026-07-11 09:46, Codex session `019f5007-c99a-7890-8cb3-dbafe817a501`.

> send a subagent to delete:
>
> * negentropy all together
> * blossom support
>
> do both of those in a git worktree and merge directly into master (no pr)

2026-08-19 08:31, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

**Wants:** Blossom upload as an idiomatic crate (`upload`, then the URL goes into the builder), never NIP-96. Wanted in NMP v1 (2026-06-14) and in NMP v2 (2026-07-11), then deleted with negentropy in fava v1 on 2026-08-19.

**Applies to fava2:** adapt, later. A separate crate if it returns; direction changed on 2026-08-19.

**On master today:** no crate. Searched `blossom` in `crates/` and `examples/`, no hit; `docs/specs/protocols.md` keeps it as an idea.

## Search

> it would be good if nmp supported search properly, apps might want to search on users (like on their about or name, etc) or they might want to search for kind:30023 containing some text... it would be good if this returned info from the cache immediately and optionally used the user's NIP-50 favorited search relays (per NIP-51 list) or apps could provide the relay to search on
> …

2026-05-18 07:39, Claude Code session `41858cd2-3a5d-4ad1-bdd0-4cbe1df2dd9d`.

> …
> the way I understand it apps want a "search" that hit across many domains. I might type "Pablo" and could mean an article or any event (i.e. a nip-50 search for an event saying "Pablo" somewhere), a user with a matching kind:0, a group, a relay I'm connected to (wss://pablo.com)
>
> I think we need to rethink from first principles what "search" means and a search could be scoped by a type of target, for example an app might say "give me whatever user matches 'pablo'" or 'give me whatever nip29 group matches 'pablo'" or 'give me any article or kind:1 that matches 'pablo'" (which would trigger a nip-50 search in the relevant relays, in addition to (obviously) checking the cache (not sure how we would do nip-50 text-based search on the cache, that's also something we need to consider probably), or
> …
> Basically, would it make sense for nmp-search or a crate like that to have something like [user types input in search] -> nmp-search searches for that input text, trying to decode if it should be an event loading (nevent,naddr,etc), a user (npub,nprofile, or nip05), and/or a text string to search the cache + nip50?
> …

2026-06-22 08:10, Codex session `019eee5b-0a65-71d1-af19-3e37f71fdbf9`.

> an important caveat that I wonder if you picked up "groups only" is something that an app that uses nmp-nip29 would know, and I wonder if crates could define scope for their search, for example imagine if an nmp-nip60 wallet crate could add a way to search on transactions or tokens from a certain mint

2026-06-22 09:29, Codex session `019eee5b-0a65-71d1-af19-3e37f71fdbf9`.

> must search go through nmp-core at all? I would expect nmp-search to be a way higher order rather than nmp-core

2026-06-22 10:00, Claude Code session `4746bae3-9ced-4254-a9b2-83385fe4c0f8`.

> also validate that if a user has a nip-51 search relay we use it without apps ahving to do anything about it (i.e. start a new nsec, publish a nip-51 search relay list and ensure that we use it transparently (i.e. our test harness doesn't do anything explicitly to make that work)

2026-06-22 10:38, Claude Code session `4746bae3-9ced-4254-a9b2-83385fe4c0f8`.

> yes blossom, no marmot, wot yes (ideally with the ability to just hook it to any query as a post-facto filter [i.e. filter without an authors filter and then filter by any given closure]), search yes …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> completely remove from everything anything related to nip-50 search; it's too early to support that …

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`.

**Wants:** search from first principles: user text is decoded (bech32, NIP-05) or searched in the cache and on NIP-50 relays, scoped by target type; crates define their own scopes; the user's NIP-51 search-relay list is used with no app action; search sits above the core. On 2026-09-15 the user told fava2 to remove all NIP-50 work as too early.

**Applies to fava2:** no for now (2026-09-15 words); the crate-scoped, above-the-core shape holds if it returns.

**On master today:** no NIP-50 relay search. Searched `search` in `crates/`: hits are a binary search in `fava-accounts` and the store tests, which still match a filter's `search` text against the cache (`fava-event-store/tests/conformance.rs`). The relay path drops the `search` field (`docs/specs/relays.md`).

## Notifications

> "NIP-65 inbox routing for reactions" ? what does that mean?

2026-05-20 05:03, Claude Code session `12b3f443-3c2d-4e47-976a-7f4ceab75343`.

> … also, if the relay rejects the event, do we get any notification so the user knows it didn't work?

2026-05-27 12:21, Codex session `019e695d-a3d7-7032-9f29-78a943cfe7ce`.

> … if an app is showing a kinds:[9999], authors:[$currentPubkey] -- for the feed of the current user
>
> and the app changes
>
> if $currentPubkey is truly reactive the exact same feed will immedaitely rerun to show the correct feed with the now-logged-in-pubkey.
>
> The reason I push-back is that, imagine if I want to make an app with multi-account and I want to keep a filter for kinds:[9999],"#p":[\<all-accounts-in-this-app>] and I could show a little indicator "oh, your account X was p-tagged"
>
> NMP should have a way to say also "sign events with this signer" without requiring setting that signer as the active account -- this is very true …
>
> … NMP should have a way to say also "sign events with this signer" without requiring setting that signer as the active account -- this is very true for NIP-f4 podcasts where each podcast has its own key, or for disposable keys where maybe someone wants to publish something with a disposable/temporary account.

2026-07-11 10:47, Codex session `019f5007-c99a-7890-8cb3-dbafe817a501`.

**Wants:** no notification feature was requested. The nearest asks are a live filter on `#p` for "your account X was tagged", the rejection of a publish reaching the user, and a question about what "NIP-65 inbox routing for reactions" means.

**Applies to fava2:** no request; live `#p` queries already cover the first.

**On master today:** no crate. Searched the capabilities digests and both person corpora for "notification": only pasted agent text and the relay-rejection question above.

## Relay management, outbox and roles

> we shouldn't have multiple sockets to the same relay -- many relays reject two websockets from the same device. Why do we need more than one connection per role? if a relay is in different roles it should just reuse the connection, not create new connections.

2026-05-18 08:37, Claude Code session `8bf75c78-7949-4fc2-a5af-85d70cfd568f`.

> indexer is just for kind:0, 3, 1xxxx kind REQs -- we should always read/write those kinds from indexer relays.
> app relays are supposed to provide a fallback, for example if we want to REQ a user that doesn't have any relay list we use the app relay as a fallback
>
> the app relay is supposed to be part of the configuration in apps, the user can change it, but for example settings could show a list of relays and their roles and have purplepag.es as an indexer relay and relay.myapp.com as an app relay
>
> when the user logs in and fetches data we fetch from the user's nip-65 relays and from app relay
>
> launch a background agent to explore how ndk works with this and how applesauce works with this (two agents)

2026-05-18 09:07, Claude Code session `41858cd2-3a5d-4ad1-bdd0-4cbe1df2dd9d`.

> the relay role should be additive, not force me to choose, a relay can be read/write AND indexer too

2026-05-19 08:26, Claude Code session `87fd49fb-4869-4c40-9a6a-96545bd2313d`.

> damus shouldn't be hardcoded ANYWHERE -- I said this A MILLION TIMES ALREADY! the relays are to be provided by the app side! including the indexer.
>
> Chirp, and any other NMP app should have in settings a place where the user can configure the relays they want, Chirp happens to default to using purplepag.es for the indexer and wss://r.f7z.io as the app relay. That's it!
>
>
> deploy a background agent to work on fixing all this!

2026-05-19 08:17, Claude Code session `fd8095ba-6ff1-4552-9ee1-5b6e79f1bb53`.

> the way nmp works it should be: we get the current user's 10002 and follows list, if the user builds a feed with an interest in "the user's follows" as the authors (or whenever we specify a pubkey in authors filter) nmp should AUTOMATICALLY fetch the 10002 of those pubkeys that it doesn't have and REQ for whatever is needed there, such as kind:0

2026-06-14 21:07, Claude Code session `ab8061fc-b277-4ba4-bf55-1532bcb1aa90`.

> … we also need to have an app relay concept which is a relay that always gets all queries regardless of outbox planning (i.e. a user might have relay1 on their kind 10002) but when we REQ we would still route the REQ to the app relay (which is app-supplied)
>
> for example user1's 10002 has [relay1, relay2, relay3, user2 has [relay2, relay4, relay5], user3 has [relay1, relay 4, relay5]
>
> the app developer sets indexerRelay:[relay0] and appRelay:[my-app-relay]
>
> REQs for kind:0,3,10002 of all three users would go to: relay0 AND my-app-relay -- AND, if we happen to already have the 10002 of some of those users (because we had queried them in the past already) we also query their relays -- say we have the kind:10002 of user1 only already cached -- if the app asks for kind:0 of all three users it would do:
>
> relay0: REQ kind:[0,10002], authors:[u1,u2,u3]
> my-app-relay: REQ kind:[0,10002], authors:[u1,u2,u3]
> relay1 and relay2: REQ kind:[0,10002], authors:[u1] --- only u1 because is the one we already had their 10002 cached for and we grab max two relays from their kind:10002
>
> then we receive the 10002 for the two users we didn't have it cached for (u2 and u3).
>
> We open a REQ in their relays:
>
> relay2 and relay4: REQ kinds:[0,10002], authors:[u2,u3]
>
> We open this subscription because perhaps the indexer has an old kind:0 or 10002 for them; we receive a newly updated 10002 so we start looking at that one; the app might receive and render the old kind:0 the indexer had and, when/if a new kind:0 comes in it's reactively gets the new kind:0 content.
>
>
>
> say later the app wants to show a feed of their kinds:[30023]
>
> it would then say "give me articles from this u1,u2,u3 authors"
>
> NMP would then
>
> my-app-relay: REQ kinds:[30023], authors:[u1,u2,u3]
> relay1: REQ kinds:[30023], authors:[u1, u3]
> relay2: REQ kinds:[30023], authors:[u1, u2]
> relay4: REQ kinds:[30023], authors:[u2, u3]
>
> // each author gets an attempted coverage of two relays per what their kind:10002 announces
>
> the other concept is fallbackRelay:
>
> it's like an app relay but we only send queries for whenever we don't have any/enough relays to satisfy.
>
> For example say we have user 4 that doesn't have a 10002 and we don't have in the app an appRelay configured.
>
> indexerRelay:[r0]
> fallbackRelay:[r1]
>
> REQs of the kinds 10002 would go to r0
> REQs for content, since we don't have a relay for the u4 go to r1.
>
> think about this and repeat it to me to see if you understood it; this is one of the most complex parts that will make everything swim-or-sink. …

2026-07-11 07:12, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> 1. top-up: if an agent only has 1 relay we use the fallback.
> 2. appRelay does suppess fallback relay
> 3. no
> 4. yes, appRelay receives writes too. Same for fallbackRelay. …
>
> … I also mentioned only `authors` but the same concept is for `p` tags -- i.e. if the user publishes an event p-tagging a user we need to publish AS WELL in the relay they expect in their 10002 (to a limit, if an event has more than 10 p-tags or if the event is a kind:3 or kind:1xxxx we don't publish in their inbox relays)
>
> so for example say user1 p-tags user2 in an event they publish:
>
> it would publish on my-app-relay (always), u1's r1, u2's r4 and u1&u2's r2
>
>
> the other thing is that some crates might override this; for example nip29 has explicit relay anchors, so nip29 needs to be able to say "what's published here MUST go to this relay", or nip17 doesn't use 10002 routing, it uses the same concepts but routes via 10050 instead of 10002. Those type of circunstances would skip appRelay and fallbackRelays entirely.
>
> Which is a great side-effect: if u4 didn't publish a 10050 event of where they want to receive their DMs, then the nip17 crate would come out with "I don't have a relay where to publish for this user" and would simply refuse to publish because it doesn't have a destination, even if there's an appRelay configured. …
>
> … I mentioned nip29 and nip17 but these are not the only ones; these are just examples of a primitive that NMP needs to support (drafts is another example; in the case of drafts is also interesting because we SHOULD use the appRelay or fallbackRelay if the user didn't publish a "drafts relays") …

2026-07-11 07:27, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

**Wants:** relay roles the app supplies, never hardcoded: `indexerRelay` (kinds 0, 3, 1xxxx only, read and write), `appRelay` (always read and written when the app is explicit), `fallbackRelay` (only when nothing else covers an author; a configured app relay suppresses it), plus the user's NIP-65. fava-router-outbox covers each author with about two of the relays their 10002 names, never all of them; a read for a pubkey with no known relay list fetches its 10002 by itself. One connection per relay, reused across roles. A publish also goes to the read relays of `p`-tagged users (not for kind 3 and 1xxxx, and not for an event with more than ten `p` tags) and to the relay where a tagged event was found; a crate such as NIP-17 or NIP-29 may override the route. Localhost and private-range relay hints need handling.

**Applies to fava2:** yes.

**On master today:** `fava-routing` runs an ordered list of routers: `fava-router-outbox` (NIP-65, takes indexer relays), `fava-router-app`, `fava-router-fallback`, `fava-router-hints` (event hints, `e` and `a` tags). `fava-relay-pools` keeps one relay per URL. `fava-relay` also holds the NIP-11 document. No localhost or private-range policy: searched `localhost|192\.168|loopback` in the routers and pools, no hit.

## Authentication (NIP-42)

> this requires a proper support at the nmp level, not reimplementing things on nwc module

2026-05-18 10:16, Claude Code session `274d6f3c-5974-48a6-a985-570ae0ae805d`.

> closed means that we need to auth and obviously we need to pop back up the subscription afterwards!

2026-06-03 18:38, Claude Code session `f1b740a8-d601-4b63-8633-072c83a6de22`.

> that's completely the wrong injection point -- nip42 should be (and I'm pretty sure already is) something the app gets called by when a relay says "I need you to auth" -- not something that a write intent says

2026-08-17 21:45, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> yes, and also if an observe() starts, relay sends "you need to auth", the app chooses to auth, the data should start flowing in without the app having to do anything.
> 
> and also, a bit more implementation specific, I would need a very strong justification to accept that observe/publish() need to handle this stuff imperatively.
> 
> the way I imagine a clean architecture would be something like
> 
> 1. observe or publish is called.
> 2. relay says that the user needs to auth.
> 3. observe/publish CAN see auth-required as a status, but this is completely independent from the functionality that causes #4
> 4. fava-wire or fava-relay or whatever the fuck sees the frames from the relay sees something from the relay that implies authentication is desired (could be the relay sending "AUTH" at any point, could be an OK or CLOSED with "auth-required: " -> this triggers execution of auth policy, the relay would stay in state auth required
> 5. the user can choose to reject or accept or ignore
> 5a. if they accept the auth happens and the relay goes into authenticated state, which causes the existing observe/publish calls that were pending to continue
> 5b. if they reject the relay goes into authentication rejected or something, which causes the existing observe/publish calls to represent that finalized state
> 5c. if the app chooses not to do anything it just remains in pending and nothing happens
> 
> 
> this is DIRECTIONALLY what I have in mind, not that it must be taken literally

2026-08-31 12:36, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> send 5 opus agents to canvas everything related to all this garbage -- all this shit is INSANELY COMPLICATED FOR NO FUCKING REASON! THIS IS SO FUCKING SIMPLE AND YOU ARE MAKING IT SO COMPLEX FOR NO FUCKING REASON!!! /simplify /simplify /simplify /simplify you piece of fuckign motherfucer!!!
> 
> 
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
> Again, fucking signals, state machines. Simple, known stuff. None of the insane stupid complexity, SRP violations, bullshit stupid shit you've been carrying.
> 
> 
> AALL THIS FUCKING SHIT MUST BE WIDELY SIMPLIFIED!
> 
> 
> 
> Oh, no, alice has REQs under the relay on state Unuathenticated but now the relay is on state Authenticated(bob) -- this is such a corner case I really don't care which way it solves, I sersiouly don't either just ignore it or fucking close alice's REQs because her relay went away (relay1.com:Unauthenticated no longer exists; it's as good as relay1.com:Disconnected from the perspective of that fucking subscription; alice's active REQs on relay1.com are saying "I need to execute on relay1.com:Connected \< x \< relay1.com:Authenticated(alice)" -- but seriously -- this is sooooooo rare that I don't care and this shit shouldn't hold any of this garbage implementation back -- this all needs to be simplified or I will lose my fucking mind

2026-09-01 15:05, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> "Whether to authenticate to a relay is a decision only the app can make" => this is not completely correct, fava could (and should) provide some primitives to help
> 
> for example fava could provide a primitive of "always_accept_authing_to_the_users_relays" which means that if the relay is in the user's 10002 or something like that we auto auth
> 
> or "never_auth_to_blocked_relays_from_follows()"

2026-09-03 10:08, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

**Wants:** AUTH belongs to the relay layer. When a relay asks (an AUTH frame, or `auth-required` on an OK or CLOSED), an app policy decides accept, reject or stay silent; the relay connection moves through states and pending REQs and publishes resume or fail on that state, so observe and publish only wait on the connection. A REQ closed for auth is restored after auth. The library ships ready policy helpers (always auth to the user's own relays, never to blocked ones).

**Applies to fava2:** yes.

**Current availability (2026-10-18):** the challenge/policy authentication implementation is absent.
The obsolete `relay-auth` executable is removed; the intended connection-owned AUTH behavior remains
in `docs/specs/authentication.md`. Current account and publishing examples do not claim AUTH coverage.

## Signing

> the login doesn't allow for nip-46, including detecting nip-46 signers installed in the phone like ../Olas does

2026-05-18 12:45, Claude Code session `582fca30-be51-4861-bb16-3788610c6fb7`.

> launch an opus agent to design a proper approach -- what I want is to be able to get an event signed by providing an existing signer such that it works with whatever signer I provided (i.e. whehter its with a local nsec, a nip46, etc) [this should be completely irrelevant for the app and handled by nmp]

2026-06-03 09:05, Claude Code session `d8869714-0ee5-4fe3-94db-1efd068b1c58`.

> > There is one unavoidable boundary: if the signer is unavailable offline, NMP can durably accept the operation, but it cannot put an unsigned fake event into an ordinary LiveQuery.
>   Immediate query-visible replacement requires signing capability.
>
> this is incorrect; we already put sig: "0000000..." while the remote signer responds; I'm very confident this is something you told me you had already done somewhere else (although I wish the sig wasn't a bunhc of 0000 but rather either null or "" or something like that or even explicitly "signature-pending")

2026-08-12 10:17, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> This shit is unnecessarily complicated. Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account.
> 
> Logged in as Alice
> 
> fava.publish(builder) signs builder’s event and publishes using relay1:authenticated(Alice) if one of exists, or relay1:unauth
> 
> fava.with_account(bob).publish(builder) signs/publishes with bob’s account on relay1:auth(bob) or relay1:unauth
> 
> Let evt = fava.with_account(bob).sign(builder)
> Fava.publish(evt) signs builder’s event with bob and publishes on relay1:auth(Alice) or relay1:unauth
> 
> /openspec-propose 
> 
> 
> All this garbage is accruing insane complexity for absolutely no good reason when all this machinery should be insanely /simplify and /cohesive

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`.

> add a part about signers
> 
> there can be different types of signers, each in their own crate, signers can take time to answer or they might be temporarily unavailable

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> * signer encryption, nip46 support are not to be done yet …

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`.

**Wants:** sign with whichever signer is attached (local key, remote, extension), invisible to the app; the current account signs unless the app names another one, one way only (`with_account`); signers live in their own crates and may answer late or be unavailable; an event awaiting a signature shows locally with an all-zero placeholder signature. Local-signer discovery (Olas, NIP-55) and NIP-46 login were wanted in NMP.

**Applies to fava2:** yes for local and delayed signers; NIP-46 is parked (2026-09-24); signer encryption was asked for on 2026-11-02.

**On master today:** `fava-signer-local` holds a private key and adapts it to the `fava_accounts::Signer` contract. No remote signer: searched `nip46|bunker|nostrconnect|nip07|nip55` in `crates/`, no hit. No encryption: searched `nip44|nip04|encrypt|decrypt` in `crates/`, no hit.

## Accounts and sessions

> "same nsec, two accounts" -> that's not a thing, same nsec, same account

2026-05-18 06:10, Claude Code session `8bf75c78-7949-4fc2-a5af-85d70cfd568f`.

> ok, fine, fix it in the right way according to the decisions of this project, what I don't want is to have to fucking login every time I open an NMP app (even when I sign in with nsec I have to login the next time)
>
> work on this and validate your work via xcode mcp

2026-05-20 07:40, Codex session `019e444c-a882-7863-b56c-936bde64af9f`.

> if the idea is to make addSigner have a make_active: bool then signInNsec/SignInBunker are irrelevant, isn't it?
>
> only create account should publish a kind:0 and kind:10002 -- that's ltierally what create account should be: create account = generate key, publish kind:0 and 10002 + call addSigner

2026-06-03 09:37, Claude Code session `d8869714-0ee5-4fe3-94db-1efd068b1c58`.

> I should be able to add a few different pubkeys/nip05s as active sessions (read only sessions) and allow me to change the session so that $currentPubkey changes and recompiles anything that depends on it and it shows that that happened

2026-07-23 23:02, Codex session `019f910d-0f10-70f0-9dc5-f11b640b01d2`.

> 5. how about NMP access a session.restore() and a session.save() -- apps provide some kind of callback or interface or soemthing that NMP calls when there's a change in session payload (i.e. a new signer is added, or a signer is removed (i.e. logged out), or the active pubkey changes), and the app calls session.restore() with the payload, and the app is in charge of saving/restoring the payload in whatever storage it wants. NMPEngine(config) could also include the config.sessions which the app calls directly with the sessions payload to restore.
>    nmp-store (or whatever is the name of the database) could provide some sugar on top that persist the unencrypted payloads in the nmp.redb database itself in case users want to use that for example.
>    What would that look like? …

2026-08-12 15:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`.

> all this runtime-attached business sounds completely made up, like all those cases, even if they were true and there was some hardware thing that the app needs to re-expose, then that's literally the same as a nip46 signer that is not currently reachable; the account is still known, it's part of the restored sessions, it's just the signer is currently "down" or whatever, but this "runtime-attached" is ltierally stupid and made up. Even if its callback attached, then the crate that implements this made up nmp-totally-fake-ios-hardware-signer crate should expose something to allow the ios app to provide again the closure. But again, this is all made up.
>
>   let alice = try await engine.addLocalSigner(secretKey: secretKey)
>
> can't we just do
>   let signer = NMPPrivateKeySigner('nsec1...')
>   let remoteSigner = NMPRemoteBunkerSigner('bunker://.....')
>   let readOnlyAcount = NMPReadOnlyAccount('someone's pubkey I don't have the pubkey for')
> engine.sessions.add(signer, active = true)
> engine.sessions.add(remoteSigner, false)
> engine.sessions.add(readOnlyAccount)
>
> /// on llogout
> engine.sessions.remove(signer)
>
> // on account switch
> engine.sessions.switch(remoteSigner)

2026-08-13 09:10, Codex session `019ffa34-cdfe-7171-a6c2-6ad978d61833`.

**Wants:** one key is one account. Create-account generates a key, publishes kind 0 and 10002, and adds the signer. Several accounts (including read-only ones by pubkey or NIP-05) and a current one; switching recompiles every `$currentPubkey` query; sign in once, never on each launch, and the app saves and restores the session payload wherever it likes.

**Applies to fava2:** yes.

**On master today:** `fava-signer`: the `Signer` trait only; scopes carry the signer and `Fava`'s default scope is the default signer. A read-only account is `Scope::with_account(PublicKey)`, an account with no signer; `Fava::apply` with it switches the current account. The app holds its signers and persists public keys and signer restoration; no crate persists secrets. Create-account that publishes kind 0 and 10002: not on master (searched `Metadata` in `fava-signer`, no hit). Example: `examples/fava-repl/modules/account`.

## Offline-first and sync

> the publish of those events should specify the events they are going to be published, which should trigger (if the relays are not connected to yet) the connection automatically -- this shouldn't be explicit on this publish flow -- any "publish this event in these relays" should kick off connecting to the relays if we are not yet connected to. Furthermore, and this is fucking important and I want you to work on it in another agent in the same worktree:
>
> all NMP apps should be offline-first, meaning, I should be able to publish to a relay while I'm offline, and the intent of publishing the event should be persisted in the local cache and publishing those events that could not be published (either because the client or the relay in question is offline) the moment a connection can be established.
>
> I want to be able to interact with apps to my heart content while offline and have all the events I published by synced to the respective destination relays.
>
>
> This is not to be hacked, this is an important architectural decision that must be designed.

2026-05-20 07:55, Codex session `019e444a-e301-7f13-b133-efc4eea66155`.

> does it use negentropy? ideally when we send a REQ to any relay with a large list of filters (i.e. >= 50 authors) and the relay supports NIP-77, it should default to using negentropy so we can be more efficient … since for something like this we'll be using kinds:[3,10000], authors:[\<user-follows>] that's 2 kinds, so >= 25 authors should use negentropy. … this should be PROPERLY built such that even if we retrieve kinds:[0,3,10002], authors:[20 pubkeys] we would count 3*20 >= 50 -> negentropy

2026-05-25 15:15, Codex session `019e5f7b-d46a-7312-b646-6657a6ca20b7`.

> wtf happened here? I ran the nmp-gallery-tui and it never showed me anything, please dont tell me this shit just waits there waiting for connectivity -- one of the PRINCIPLES of NMP is that its offline first -- apps are supposed to just work! even if offline... we simply don't have any data to show, but for the app to just sit there doing nothing waiting on fucking network activity its INSANE!
> …
> Write a note on the product specs or principles that NMP apps MUST be offline first and MUST work reliably even with flaky relays (do this in a background agent and have that PRed - do that on its own git worktree)

2026-05-26 17:51, Claude Code session `63a65688-6548-4581-9ed1-145e2700ed6d`.

> and very important: given the offline-first doctrine, even if the kind:3 couldn't be published anywhere, the "follow" even state change should be reflected immediately by the mere fact that the local cache stores the signed event -- once the user is back online or whatever, the unpublished events are supposed to go out, but the fact that the user signed an event, it doesn't matter if its published to relays or not, the state must be properly refleted automatically -- this shouldn't be happening explicitly, this functionality should be the result of proper architecture that makes events that go into the local cache reflect state JUST AS IF they had been published to relays -- again, make sure this is PROPERLY architecture using `codex exec` -- I was pretty sure this had already been implemented in this way so this might already be happening -- before writing ANY code -- explore and identify what's happening -- I want to discuss the write impleemntation approach before you change anything since this is all very core, low-level stuff of NMP

2026-06-19 12:22, Claude Code session `e6b44a84-8cfc-48b2-863a-58382398b5df`.

> … negentropy yes. …

2026-07-11 04:59, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> … REQ-HIST-002: let's not do any automatic negentropy, at least not for now; apps that know they need to do a lot of syncing can explicitly demand negentropy syncing. …

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. A ruling on an agent's candidate requirement for history sync.

**Wants:** every app works offline and against flaky relays: the intent to publish is stored and delivered when a connection can be made, and the locally signed event changes state exactly as if it had reached a relay. Negentropy: wanted as automatic above about 50 authors (May), "negentropy yes" for NMP v2 (2026-07-11), deleted in fava v1 on 2026-08-19, and on the same day "no automatic negentropy"; apps may ask for it explicitly.

**Applies to fava2:** yes for offline-first; negentropy parked and never automatic.

**On master today:** `fava-publications` (its `FileUnpublishedQueue` JSON file) keeps durable local publication intent; `fava-follows` shows an unsigned local follow at once. Negentropy: no crate, searched `negentropy|nip77` in `crates/`, no hit; `docs/specs/relays.md` states NIP-77 messages are ignored.

## Storage and cache

> the REQs should be there and hit the right relays, but OBVIOUSLY the stuff we have cached should come back IMMEDIATELY!

2026-05-18 19:04, Claude Code session `cc7dc68a-1fcd-49fe-98be-198f17b6d59e`.

> EVERY event (other than ephemeral kinds (2xxxx)) should be cached! always! this is insane! -- send an opus agent to research and file a bug report about this

2026-06-15 08:35, Claude Code session `78b50727-bccd-4088-8493-a07624a4fa83`.

> wait, are you literally just working on fixing this one thing while keeping all the bad design instead of incorporating everything we should from nostrdb? like are you not even going to replace the horrible storage of events as fucking json instead of binary??!??!

2026-07-12 21:08, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`.

> the encryption this is unnecessary; the database is in the user's device -- it's already trusted... -- wherever that "says no plaintext may
>      reach persistence." rule its at it's complete bullshit and needs to be corrected …

2026-08-12 18:05, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`.

> whatever the fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST -- THAT'S IT

2026-08-17 15:15, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> this is 100% not needed. 100%. Complete deletion. Any type of "persistence error" is completely fine to just lose the data.

2026-08-18 20:29, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

**Wants:** everything that is not ephemeral is cached, always, and the cache answers before any relay ("cached events come back immediately"); each signature is verified once, at ingest; events are stored parsed and binary the way nostrdb does, not as JSON; no encryption at rest, and losing local data to a write fault is acceptable (the database is mostly a cache).

**Applies to fava2:** yes.

**On master today:** `fava-event-store` (contract and conformance suite) with `fava-event-store-sqlite`; `fava-events` owns verify-once ingest, deduplication, provenance, replaceable winners, expiration; `fava-event-model` holds NIP-09 applicability. No LMDB or nostrdb (searched `lmdb|nostrdb` in `crates/`, no hit).

## Publishing

> no backwards compatibility!!!! I told you this so many times!!!
>
> I dont think unsigned should exist nor draft; I think "event builder" is a better name for what this is?
>
> it should demand the kind
>
> nip22 comment to prevent twice producing the same identical bytes; that check is absolutely stupid and shouldn't exist -- if it did, it wouldn't be a nip22 concern it would be a concern of any event -- and its not a concern -- we don't need that shit at all. -- so "the cost of folding" is non-existent.
>
> about identity: it should default to using the identity active with an optional signer; whether it's on the call to creating the event builder or a .with().. I don't have a strong preference one way or the other; whatever is more ergonomic.

2026-07-28 16:08, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> to be even more clear:
>
> the app should be able to say "publish this event" and it would default to using outbox. "publish this dm" and it would use nip17 routing, without the app having to say which are the nip17 relays that should be used -> the nip17 crate provides the relays that need to be used for communication between two pubkeys. "publish this wiki" and nmp-wiki would provide an overridable relay that respects the underlying user's wishes. "publish this kind:1 to this nip29 group" and the nmp-nip29 crate would route to which group (h tag and relays) it belongs to. Or the app might say "publish this event to this exact relay I'm giving you". It just might be, for example, that the user sees a cool event from someone they follow and they right click in their app and decide to publish that exact signed event, as-is (i.e. signed by the user they follow) to their own personal archive relay.

2026-07-28 20:23, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> 1. yes, but the app needs to be able to know about this; this is not unique to nip29 in anyway nor should require any nip29 machinery; this is something that must be present throughout any publishing flow. I.e. if I try to publish a kind:1 which routing says that should have published to relay 1, 2, 3 and 4, the app needs to know which relays accepted it, which relays rejected it and why (i.e. relay unreachable (temporary, might be retried), "this user is not allowed to write to this relay" (permanent)) -- again, this has nothing to do with nip29, we just need to verify this is already possible, and has BDD scenarios covering it profoundly (send opus subagents) …

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> … I WANT THE SIMPLEST DESIGN THAT ACCOMPLISHES AN APP NOT HAVING TO CARE PAST "NMP ACCEPTED THE FUCKING PUBLISHING" AND AN APP BEING ABLE TO SHOW THE RELAYS THE EVENT SHOULD BE PUBLISHED TO PER WHARTEVER FUCKING ROUTING WAS DECIDED, AND WHETHER/WHEN IT PUBLISHED TO THOSE FUCKING RELAYS …

2026-08-17 15:35, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> by default: publish per outbox
> app relays ALWAYS FUCKING READ AND FUCKING WRITE IN THEM
> indexers: always publish kind:0, kind:3, kind:1xxxx events in them

2026-08-17 21:28, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> add the edit parts where we can save stuff like let follow = bob.follow(alice); fava.publish(follow) and if we find in relay3.com a newer kind:3 bob had published we can add alice's pubkey to THAT newer event and publish it again to all the relays we had intended to publish, including the created_at mgmt stuff

2026-09-03 08:24, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

**Wants:** three separate steps (build, sign, publish). "Publish" takes the builder and defaults to outbox; a crate may set its own routing (NIP-17, NIP-29, drafts) or the app names exact relays. The app sees that the write was accepted and which relays accepted or rejected it, and why. A follow is an edit: if a newer replaceable event turns up on a relay, the edit applies to that one and goes to the same relays.

**Applies to fava2:** yes.

**On master today:** `fava-publications` (durable intent, destinations, answers), `fava-scope` (account and relay override), `fava::publish`, routing as above. Edits that rebase on a newer replaceable event: not met.

## Reactive queries

> /fork this is also incorrect -- the goal of this "the people I follow" was not to create a new door -- the goal was to have some kind of marker like authors: [$PEOPLE_I_FOLLOW] -- and $PEOPLE_I_FOLLOW would be a reactive value that recompiles the filter on changes -- the app wouldn't need to know what $PEOPLE_I_FOLLOW expands to nor when some reactivity causes the filter to create a new subscription because someone was followed/unfollowed -- this is yet another bug that we must also investigate and file -- we even, at some point and I think it was captured in a github issue at some point or in some doc (send a few sonnet agents to investigate) the idea of $PEOPLE_I_FOLLOW as a magic variable, this could also be expressed as what NDK svelte calls $metaSubscribe where a nostr filter is dependent on the result of another nostr filter, in that sense `kinds:[1], authors:[result({kinds:[3], authors:[$CURRENT_USER]}, (event) => { event.map((e) => e.tags.all("p") ) } )]` (this is just pseudocode to illustrate the idea of a persistent subscription for kinds:[3], authors:[$CURRENT_USER] gets translated into a subscription for kinds:[1], authors:[\<everyone-in-the-p-tag-of-the-list>] -- which could be used as well for any kind of other subscription, for example a feed of the posts from people that are in a mute list, or a feed of the posts of people that are in follow packs of the people I follow)

2026-06-25 21:00, Claude Code session `44730485-3ee0-46c4-b06a-5037afca5b0f`.

> don't you see that even your suggestion of calling this shit "open_observed_projection" shows that this is insanely complex for no reason? this is fucking crazy! the way for an NDK app, for example, to say "I want events from this filter is"; const sub = ndk.subscribe({ filters: [ kinds:[99999], authors: [\<peuple-the-user-follows] } })
>
>
> that's fucking it! sub.on("event") is emitted when events come in.
>
> The NMP equivalent is fucking insanely complex!

2026-06-28 09:35, Claude Code session `a94ce715-1970-433d-bea3-7702b717dc33`.

> this is how EVERYTHING works -- all REQs, unless very explicitly pinned to a relay go down this route -- your "nmp.feed.home" justification applies to EVERYTHING!

2026-06-28 09:41, Claude Code session `a94ce715-1970-433d-bea3-7702b717dc33`.

> we're working on reactivity stuff -- look at github issues and prs from today. In that context:
>
> a good example of what I have in mind that should be made possible easily with this reactivity stuff is for an app to say "I want a feed of all kind x in all groups I have in my nip-51 list of nip29 groups" an app should be able to express that very easily and get a reactive feed of that, even if, from a different app, I join a new channel and add it to my list of nip51 channels, the app should start seeing stuff from that channel coming in without having to do anything.
>
> what would the code for an app look like to do that once all the reactivity stuff we're working on lands?

2026-07-01 13:21, Codex session `019f1dd5-59c1-76a2-9d81-de6525c5be49`.

> 1. yes -- I don't know if that's possible but it would be cool if apps/crates can define their reactive "macros" or reactive thingys, for example an obvious one that 80% of social apps will use is $myFollows which translates to a REQ kinds:[3], authors:[$currentPubkey] --- although perhaps this is a different concept and not a reactive input? I don't know, but I was thinking that like the nip29 crate could offer a $currentUserChannels that expands to a list of channels metadata (39000) with the relay it carries or something …

2026-07-11 11:14, Codex session `019f5007-c99a-7890-8cb3-dbafe817a501`.

> what's the .await? at the end of the observe? the idea is that the observe is reactive, right?
>
> use examples that illustrate the reactive nature, for example let's make a feed of "all chat messages of all groups the people I follow have in their 1009" -- put that as the first example

2026-08-24 14:48, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

**Wants:** `subscribe(filter)` as simple as NDK's, with every filter split across relays by outbox; filters that take other queries as input ("kind 1 by the p tags of my kind 3"), so `$currentPubkey` or `$myFollows` changes recompile the subscription; reactive macros defined by crates; observe is reactive, with no `await` on it.

**Applies to fava2:** yes. It is the base of the product.

**Current availability (2026-10-18):** `fava-live` provides changing values; fava-observations owns final
event selection, and fava-subscriptions owns relay demand. The query/routing explorer demonstrates live
author and follow inputs. The removed group-dependent feed is not proof of the desired full chain.

### Unknown filter keys (revisit)

> re: unknown keys in filters: ok, that's fine; jot down as something to revisit in the future because we will need it

2026-11-03, Claude Code session `e36bbda3-6238-472d-bd71-66d4fcfde555` (the questions are in the
[ledger](../EXPLICIT_REQUIREMENTS.md#unknown-filter-keys-deferred-needed-later)).

**Wants:** an app can send a filter key fava does not know (`{ some_made_up_filter: [..] }`), such
as a relay-side NIP extension.

**Today:** rejected. `FilterSnapshot` has fixed fields (`crates/fava-primitives/src/filter.rs`),
and the REPL errors with "`x` is not a NIP-01 filter key".

**What it needs:** comparing filters is easy (keep unknown keys as opaque values; equal only if
equal, so such a filter shares a REQ only with an identical one). The hard part is matching: a
subscription matches every event from fava-events against its filter and cannot evaluate an unknown
key. The likely shape is that a filter with unknown keys reads nothing from the cache and admits
only events that arrived on its own REQ, which needs per-REQ provenance that fava-observations and
fava-subscriptions do not track today. Design it against the first concrete extension that needs it.

## Platform bindings

> f-01.. wasm is not for v1 -- so reprioritize anything on backlog about wasm to be on backlog-v2.md -- let's start cutting down the crap we have on backlog.md

2026-06-01 17:22, Claude Code session `bbd5fe79-cd71-4de0-ba9f-f3684520a03f`.

> the a for x and b for y has beaten us in the past many times -- why isn't it UniFFI for everything? shouldn't iit be?

2026-06-29 06:55, Claude Code session `3c942260-311d-4e00-8bcc-204045ea87b3`.

> … 2. I think the internals might be too large, too complex and, for example, podcast-player is *barely* a nostr app, it barely uses nostr, yet it has to be tied to a nostr app framework -- that is just wrong -- an app shouldn't need to buy a whole way of architecting itself just to talk to nostr via NMP …
>
> … 4. just the storage part is just wrong; outbox and routing, and all that stuff is real work NMP should supply

2026-07-10 20:08, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> this makes no sense, obviously swift/kotlin apps also need this -- but furthermore, do swift/kotlin apps don't get to dictate what features of nmp they want to use?

2026-08-11 10:51, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`.

> the fact that canary is 13k lines of code kinda of points at the problem, doesn't it? anyways, yes, we should keep both, but we should focus on the rust part, ignore the ffi, swift, kotlin stuff until we are able, and IF we are able (I seriously have my doubts we can salvage this codebase), to clean things up, remove all the churn.
>
> Until I greenlight this we should even consider completely deleting all ffi/swift/kotlin code in a way that we can bring it back in pieces when/i the moment comes

2026-08-19 15:05, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> you, again, got completely side tracked by stupid fucking mundane details instead of keeping the actual thing I'm fucking telling you to do in mind.
>
> let me be very fucking clear you piece of shit:
>
> send a fuckign agent to fucking delete and commit to master all fucking partiy, ffi, swift, kotlin fucking shit you piece of fucking retarded motherfucker

2026-08-19 15:15, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

**Wants:** all logic in Rust and the native shell only draws. In NMP: JSON replaced by FlatBuffers (2026-05-26), UniFFI for everything (2026-06-29), wasm moved after v1; NMP apps should not "buy a whole way of architecting". Native apps get outbox routing and choose which features to link. On 2026-08-19 fava v1 deleted parity, FFI, Swift and Kotlin to get Rust workable.

**Applies to fava2:** no for now. Rust only; the logic-in-Rust rule holds if bindings return.

**On master today:** none. Searched `uniffi|flatbuffers|wasm|swift|kotlin|android` in `crates/` and `Cargo.toml`, no hit.

## UI components

> … I want to start shipping reusable components that apps can install/update later, starting with content rendering since its the most complex stuff and most needed throughout apps … ideally we can have different content rendering widgets, for example a minimalistic mention that is used when "hey nostr:npub1..." and other variation that is richer with press-and-hold to view a preview of the user for example... apps can decide what renderer to install for example (NDK's svelte/registry is very rich on this)

2026-05-25 09:15, Codex session `019e5e57-b1a4-7963-8823-b58167d49ff7`.

> the nostr avatar, profile name, all that shit should ONLY have a pubkey, it should ONLY be "render this pubkey" and use the relevant component .. no fallbacks, no hacks, no workarounds, no warming up of cache, no cheating!

2026-05-28 10:09, Claude Code session `8bd548b9-af6d-4108-bc64-16ebf8dfa4f7`.

> the fundamnetal aspect is that the components handle reactivity themselves and the app doesn't need to worry about it -- the app just says to the component "render avatar of pubkey xxx" and the component handles reactivity in whatever fashion makes sense for that specific platform.
>
> Does that make sense?

2026-05-28 10:33, Codex session `019e6e20-7b14-7d23-a2d6-b0c711d8e19f`.

> no, the goal of these fucking components is that we can copy them in any app; the nmp-gallery rust kernel should be basically almost inexistent because the components should ONLY leverage stuff that's already hooked up and exposed from the nmp kernel!

2026-05-29 20:24, Claude Code session `6a951af3-7b08-4d8d-adfd-361609270d50`.

> ok... and are you going to create a proper design, architecture or what? yes, of course it should be optional, not part of nmp core but a set of ui building blocks for multiple platforms that render things well, are constructed with extensibility, ideally the app owns it like I had in ../nostr-multi-platform where apps could install the components in their codebase -- it doesn't need to be that, but apps shouldn't need to take-it-or-leave it -- that's why I thought about the shadcn concept, it doesn't need to be that approach, but it should allow for that type of properly-styled-default useful components, built of bits-ui style primitives that allow apps to get very sensible defaults and take it in whatever direction they want -- explore directions and what's the proper design -- don't handwave this away anymore -- this is unacceptable

2026-07-12 16:00, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`.

> there should be a simple "follow" action from nmp itself; the button mustn't own the logic

2026-07-13 05:11, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`.

**Wants:** optional, copyable components (avatar, name, content, follow button) for several platforms; the app says "render the avatar of pubkey X" and the component handles reactivity; components use only what the kernel already exposes; the follow action belongs to the library, not to the button; a gallery with real events only.

**Applies to fava2:** no. UI is out of scope; the rule "logic in the library, none in the button" carries over.

**On master today:** none. Searched `avatar|ui.component` in `crates/`, no hit.

## Testing, end-to-end and CI

> add instructions to the agents.md in that directory (the tui) that all new features MUST be tested e2e using rexpect with real relays and relay code, etc …

2026-05-21 21:27, Claude Code session `f9938ae5-cc1b-4aaa-a6cb-6212e31dacf6`.

> the app MUST connect to ACTUAL relays and GATHER the data!

2026-05-25 14:52, Claude Code session `53838558-81bd-433d-a46d-d117ecebb361`.

> don't just "disable" them. DELETE THE FUCKING SCRIPTS -- THEY ARE GARBAGE, THEY DONT DO ANYTHING, THEY ARE JUST THERE FOR YOU TO THINK YOU ARE DOING SOMETHING PRODUCTIVE BUT YOU ARE JUST A MOTHERFUCKER GETTING IN THE WAY OF ACTUALLY FINISHING THINGS, I TOLD YOU LIKE 4 OR 5 TIMES TO DELETE THESE FUCKING SCRIPTS ALREADY -- I DONT WANT A SINGLE FUCKING CI FUCKING BULLSHIT TO RUN UNTIL I FUCKING SAY SO!

2026-08-15 18:23, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> if something sucks on fava stop -- nip29-test is just a DX tester of fava -- you shouldn't try to benf nip29-test to work around fava suckiness -- we want to fix fava

2026-08-26 14:17, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`.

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

2026-08-27 20:24, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> another thing that is super important:
> 
> the whole point of e2e apps is to prove and guarantee that things work and that fava and its creates and features are really really fucking good, a bad DX is as bad as a failed crate that doesn't do what it's meant to do.
> 
> so when building e2e apps we must not only check that things work as we expect, but also that the e2e app doesn't need to do any unnecessary ceremony, bend over backwards to accommodate some unconfortable design, or that we ask the app to do things that fava should provide its users.
> 
> This is absolutely fundamental.
> 
> The README we create for the e2e app should serve as a way of showcasing or explaining, to an external consumer how the e2e does things, for example, maybe at some point we have a article feed, so the readme of the e2e app could showcase how we it uses fava to create a complex feed in a very simple DSL and make it very appealing and approachable.

2026-08-27 20:50, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

**Wants:** everything proven end to end against real relays and real data, no fake data; example apps a person can use (a REPL with scenarios and captured variables) that exercise the whole public API and show poor developer experience; when the app bends to fit the library, fix the library, not the app; slow CI is deleted, not disabled.

**Applies to fava2:** yes.

**Current availability (2026-10-28):** `examples/fava-repl` is the one REPL and `e2e-support`
owns relay fixtures. Its showcases are `account`, `event_builder`, `nip19`,
`publication_progress`, `replaceable_update`, `subscriptions`, `relays` and `routing`
(e2e-apps A87). Group-dependent feed, NIP-29 and AUTH
coverage remain unimplemented; their obsolete executables are removed. Gates: `docs/specs/verification.md`.

## Tooling and developer experience

> nip29 doesn't own kind 9/11!!!! 
>
> but this is a very good side-effect if we build this shit right
>
> I want to be able to run some fucking command in the NMP codebase or any nmp-app's codebase and be able to get a completely compile-true version of "what does each crate own"?
>
> i.e. I would like to be able ot run ... whatever `cargo run .... | grep kind:9 | grep nmp-nip29 | wc -l` and validate that it properly comes back with 0. Or `nmp crate-ownership` and read exactly what nmp-planner does, what kinds it understands and be able to verify no other crate is trying to replicate its responsibilities. …

2026-06-30 08:16, Codex session `019f1771-3da5-7d63-9dec-133bf4f1759a`.

> read 2607 -- this is not quite what I had in mind -- the idea is that a projection-key/action/schema MUST be declared for it to be usable -- not that crate-ownership would audit it but rahter that NMP wouldn't even compile or be able to merge if something like this exist in a crate without being explicitly declared.
>
> But let me know if I'm taking it too far and a strit guard like this would have performance or insane complexity concerns -- what I want is to lean in as much as possible on strict stuff that can be circunvented by rogue agents

2026-07-01 13:17, Codex session `019f1dd1-07da-7650-ac6b-b1c2c383c0f1`.

> and obviously remove any code that is there only to support those binaries -- the more we cleanup  the better, don't just leave stuff behind "just in case"

2026-07-02 09:39, Codex session `019f221e-d9d2-7473-a1a2-8eafbea46fae`.

> /goal ok, its completly hallucinated; also delete, delete the files, delete the script, delete the CI bullshit, delete the agents.md comment, delte, delete, delete -- we are REMOVING stupid things, we are REMOVING LOC, we are REMOVING surface, ok?

2026-08-13 19:32, Claude Code session `1555a6a2-5086-48e3-9e95-2478574b6efa`.

> ok, so we need some kind of script that will generate a full list of all public/exported symbols that any crate provides; that script should ensure that each crate's readme.md lists everything and doesn't list stuff that's no longer relevant.
>
> the list should be in a table or something like that where we can add text to describe what the fucking thing is. Cover classes, modules, symbols, whatever.
>
> and it should be CI gated such that we cna't merge without modified crates don't miss updating the readme
>
> the crate's readme should be able to have other stuff, obivously, like manually added descriptions and whatnot.
>
> let's start with that and generate the table of the simple groups crate so I can review it

2026-08-24 08:44, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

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

2026-08-26 11:39, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> Remove that; I don’t need it anymore. Nor the list of symbols it adds in the readme (remove it from all the readmes) and commit in main

2026-08-30 05:11, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. Withdraws the generated symbol list and its gate of 2026-08-24 08:44.

**Wants:** a compile-true report of what each crate owns and declares, so a stray kind or string is visible; a generated list of every public symbol per crate with a description (asked 2026-08-24, withdrawn with its README lists on 2026-08-30); delete unused binaries, scripts and surface instead of keeping them "just in case"; per-crate README from data with code samples.

**Applies to fava2:** adapt. The enforced ownership and the deletion rule hold; the symbol list and its gate were withdrawn.

**On master today:** `.symbol-gate/policy.toml` still exists although the user withdrew the symbol gate (2026-08-30); per-crate `README.md` files exist. Ownership report: searched `ownership|crate-owner|what each crate owns` in `tools`, `.symbol-gate`, `Cargo.toml`, `BUILD.bazel`, `docs/specs/verification.md`: no hit.

## Other kinds, drafts, wiki and relay documents

> wait, why are you introdiucing kinds again in the core code? we explicitly had removed subscribing to kinds 1, 6 since that hardcodes a kind:1 client but this is for any type of client -- what the fuck are you doing?

2026-05-28 09:01, Codex session `019e6da2-c948-77e2-ae69-d684f04b82e5`.

> now, for this PublishNote, PublishProfile -- why do we need those two kind-specific publish flows? a kind 1 or a kind 0 is.... just an event... why implemetn anything specific about them?

2026-06-03 09:39, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`.

> the way I understand it, apps should be able to create their own kind builders, so I could have an app that makes up its own kind schema

2026-06-29 09:48, Claude Code session `898a41b5-68e0-4b0f-b16c-c6072454bd6a`.

> publish a gh issue to explore this question and design space, make it clear that the intent goal is what I stated -- an app should easily be able to define its made up kind with its schema builder and whatnot and should be a first-class citizen. Don't add your commentary on how to do this

2026-06-29 10:11, Claude Code session `898a41b5-68e0-4b0f-b16c-c6072454bd6a`.

> one thing that I think NMP v1 had write is the separation with crates; the reactios nip crate encoded what reactions meant -- apps that didn't care about reactions didn't need to pack any type of .react() or .unreact() functionality -- it all came down from whether they enabled a crate (or maybe it should be a "feature" flag -- I don't know) -- but we shouldn't drop a bunch of non-primitive functionality into something that all apps using NMP must carry because we'll end up with very specific things otherwise (like if we add support for FollowPacks we don't want all apps to carry the burden of all that functionality packed)

2026-07-11 06:06, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

> let's steer away from any receipe or any packaging that blesses/solidifies any content kind over another -- look at your example "myFollowsNotes" -- I want to steer VERY clear of NMP encoding any type of kind:1 bias, specially early on. Perhaps at some later point we revisit this; but all agents are constantly biasing work towards favoring kind:1 over other kinds and I want to make sure that NMP doesn't follow this bias

2026-07-11 09:02, Codex session `019f5007-c99a-7890-8cb3-dbafe817a501`.

**Wants:** no kind is special in the core (no kind 1 bias, no publish-note or publish-profile flow); an app's own kinds and schema builders are first-class; per-NIP crates an app opts into. Also asked for: drafts (NIP-37 and 10013, own routing, not now), wiki (own relays), reactive NIP-11 relay documents and relay UI primitives, NIP-66 review, NIP-84 highlights.

**Applies to fava2:** yes for kind neutrality and app-defined kinds; drafts, wiki and NIP-66 are not requested in fava2.

**Current availability (2026-10-18):** the generic event owners are kind-agnostic; `fava-follows`
provides NIP-02. The NIP-29 implementation is absent. Drafts, wiki and NIP-66 remain outside this
cleanup. NIP-11 documents belong to `fava-relay`.

## Summary

| Capability | Applies | On master | Note |
|---|---|---|---|
| Profiles | yes | no crate | best-effort name and avatar, demand from the presentation layer, no spinner |
| Social graph | yes / adapt | `fava-follows`; web of trust: none | web of trust wanted as a client-side filter, not requested in fava2 |
| Lists | adapt | `fava-simple-groups` (`10009`) on `fava-nip51`; bookmarks: none | one crate per list concept, `fava-nip51` shared edit primitive; encrypted items build on signer encryption |
| Mutes and blocks | adapt | none | mute list and blocked relays; blocked relays never connected |
| Reactions | yes | none | builder; counting deferred (2026-10-22) |
| Threads and replies | yes | `fava-event-builder` (`reply`, `repost`, `thread_root`, `thread_parent`, `reply_filter`); reading: live query | NIP-10 or NIP-22 chosen from the target |
| Feeds | adapt | `fava-feed`: merged ordered list, older pages | perspectives, repost items remain the app's |
| Articles and content rendering | adapt | none | typed builder idea; rendering out of scope |
| Direct messages | parked | none | own routing crate; "no marmot" (2026-07-11) |
| Groups (NIP-29) | yes | implementation absent | group requirements retained; no runnable group example |
| Zaps and NWC | parked | none | app says "zap"; not until v2 |
| Cashu and nutzaps | parked | none | app says "pay X"; not until v2 |
| Media and Blossom | adapt, later | none | Blossom only, never NIP-96; deleted 2026-08-19 in fava v1 |
| Search | no | store text match only | NIP-50 removed 2026-09-15 |
| Notifications | no request | none | live `#p` queries cover the nearest ask |
| Relay management and outbox | yes | `fava-routing`, four routers, `fava-relay`, `fava-relay-pools` | localhost and private-range policy absent |
| Authentication | yes | challenge/policy implementation absent | connection-owned behavior still required |
| Signing | yes; NIP-46 parked; encryption designed | `fava-signer-local` | NIP-46 parked on 2026-09-24; encryption asked for on 2026-11-02 |
| Accounts | yes | `fava-signer` | create-account that publishes kind 0 and 10002: not met |
| Offline-first and sync | yes; negentropy parked | `fava-publications`, JSON file store; negentropy: none | negentropy never automatic |
| Storage and cache | yes | `fava-event-store`, `fava-event-store-sqlite`, `fava-events` | verify once at ingest |
| Publishing | yes | `fava-publications`, `fava-scope`, `fava::publish` | rebase onto a newer replaceable event: not met |
| Reactive queries | yes | `fava-live`, `fava-subscriptions` | base of the product |
| Platform bindings | no | none | Rust only; logic-in-Rust rule holds |
| UI components | no | none | logic stays in the library |
| Testing, e2e and CI | yes | `examples/fava-repl`, `e2e-support` | slow CI deleted |
| Tooling | adapt | `.symbol-gate` (withdrawn by the user 2026-08-30, still present), crate READMEs | no ownership report found |
| Other kinds, drafts, wiki | yes / not requested | kind-agnostic core; drafts and wiki: none | app-defined kinds first-class |
