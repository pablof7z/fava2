# Protocols

The protocol boundaries for Nostr values, decoders and event builders an app uses.
`fava-follows` (NIP-02), `fava-profile` ([kind 0](profile.md)), `fava-napplets` ([NIP-5D](napplets.md)), `fava-blossom` ([Blossom](blossom.md)) and `fava-nip19` are implemented.
`fava-simple-groups` provides NIP-29 publishing, management drafts, saved lists, event and
membership reads, relay discovery and live group metadata. Protocol crates that need
subscriptions use `fava` the way an app does.
fava-live are in [fava-live](live-values.md), subscriptions in
[fava-subscriptions](subscriptions.md), publishing in [fava-publications](publications.md), operation
contexts in [fava-scope](scope.md), and the rules every crate follows in [Product](product.md).

## Requested

In time order within each part. Most words before 2026-09-03 were said about NMP or the first
Fava, the libraries fava2 replaces; they are quoted where the direction still holds for fava2.

### Protocol crates and their boundaries

> there should be a simple "follow" action from nmp itself; the button mustn't own the logic

2026-07-13 05:11, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`. An agent planned a follow
button around a NIP-02 live resource. The follow action belongs to the library's NIP-02 support,
not to app code.

> room-query? wait, did you literally just worked on nip29 stuff? the database shouldn't have any nip29 awareness specifically; what have you been working on??

2026-07-13 07:14, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`. *Adjacent* (event store):
the store knows no protocol; NIP-29 meaning stays in the NIP-29 crate.

> … Exceptions are almost always bad design coupling with things that shouldn't have any concern with other modules. …
>
> So, what is this "NMPEngine.groupMessageIntent" ? because that sounds a lot like nip29 wording/concerns are leaking out of the nip29 crate; which would be a travesty

2026-07-26 01:20, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`.

> I fucking obviously don't want you to say "its not supported, go fuck yourself" I obviously want to work in adding fucking ip29 support!!! jesuss christ!

2026-07-28 15:12, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> you shouldn't design about what mosaico does!

2026-07-28 15:33, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, after asking an agent for
example shapes of publishing into a NIP-29 group (15:27) and to propose them to another agent
(15:32).

> you should prioritize around what's RIGHT for all apps; not a fucking SINGLE app, are you insane?

2026-07-28 15:33, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> literally all events, nip29 or not, have the same problem; obviously nmp should allows for the creation and signing without having to specify pubkey, created_at; there should be something that allows apps to say "here is the event, roughly, that I want" and nmp would fill in whatever is missing (i.e. no created at? add it. no pubkey? add it. no id? add it) the app should just say "use the active signer" or "use this explicit signer" (for when it wants to publish with a signer that is not the currently logged in one)
>
> this is not particular to nip29 in anyway and should be resolved by nmp but not in a way that nip29 is concerned about; it's the same for everything

2026-07-28 15:47, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Adjacent*
(publications): filling in what an event lacks and choosing its signer belong to publishing, for
every event; a protocol crate does not do them.

> … 3. bare. … there are many many reasons to publish to a specific relay instead of outbox. … Or a nip-17 crate should publish to the user's DM relays. …
>
> 4. that OBVIOUSLY belongs in the nmp-nip29 crate! nmp doesn't know about ANY of this, but the nip29 crate does!

2026-07-28 20:16, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, answering an agent's
questions on the relay type for explicit publishing (3) and where group logic lives (4).

> … the app should be able to say "publish this event" and it would default to using outbox. "publish this dm" and it would use nip17 routing, without the app having to say which are the nip17 relays that should be used -> the nip17 crate provides the relays that need to be used for communication between two pubkeys. "publish this wiki" and nmp-wiki would provide an overridable relay that respects the underlying user's wishes. "publish this kind:1 to this nip29 group" and the nmp-nip29 crate would route to which group (h tag and relays) it belongs to. Or the app might say "publish this event to this exact relay I'm giving you". …

2026-07-28 20:23, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Adjacent* (routing):
a protocol crate supplies where its events go.

> I think it's absolutely not required, all that should we might say is what routing to use: "nip17", "outbox", "nip29", "explicit" (meaning the app says explicitly which relays to use and that is that no matter what else happens),  "draft" (yes, nmp-draft should provide its own routing)... …

2026-07-28 20:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Adjacent* (routing): an idea
that a drafts crate, like the NIP-17 and NIP-29 crates, supplies its own routing. The rest of the
message is about the publishing queue ([fava-publications](publications.md)).

> … 1. no table; if the crate isn't linked the app isn't sending DMs …

2026-07-28 21:19, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Item 1 of the message
quoted under [Simple groups](#simple-groups): without the NIP-17 crate there is no DM routing,
and the core keeps no table of protocol routes for it.

> I don't understand your warning about "no linked crate → no DMs," -- are you saying that an app could hand roll their own giftwrap and yolo it? Yes, of course! preventing that would require making nmp impossible to work with! if a developer wants to shoot themselves on the foot we need to let them do that … I meant that any routing crate should use the querying system to retrieve the data they need! …

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. An app may build any
protocol's events itself, without its crate.

> the more I think about it the more I think that dropping a bunch of nip-related things that happen to be lists into nmp-nip51 crate is not the right way.
>
> For example, if I want to view/edit the 10009 kind, the nmp-nip29 crate should be sufficient; just because the kind is defined in nip51 doesn't mean that the conceptual concern is bounded to the nip51 crate -- thoughts?

2026-08-12 08:45, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> ok, this is exactly why I asked you for the nip51 examples. ALL of those are WRONG. NONE of those belong in nip51. NIP-51, as it stands, is a dumping ground of completely unrealted concepts (mute list, followsets, bookmarks, pinned events) and all they have in common is that the semantics are the same.
>
> ALL those examples should be independent crates, whenever we want to support them, that provide that functionality like nmp-bookmarks, nmp-followset, nmp-mutes, etc, etc

2026-08-12 10:20, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> … a kind:0 would say something like profile = currentUser.profile; profile.setName("pablo") -- ok, so that tells the whatever specific crate, like nmp-profile or whatever "set the name to pablo".
>
> that crate knows that the encoding happens in json content in a kind:0
>
> but the json edit thing you wrote in this document-edit crate makes the underlying infrastructure aware of different encoding semantics, what if later we have a replaceable event that is for example nmp-long-form and I write article = nmp::long_form....; article.set_title("new title") …

2026-08-12 21:42, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. How a protocol encodes its
data is its crate's knowledge, not the shared layers'.

> what if the conflict resolution was implemented by each crate that wants to? for example nmp-profile would call under profile.setName("pablo"); profile.setNip05("_@f7z.io"); profile.save() -> new event edit with "profile set name to 'pablo' and set nip05 to '_@f7z.io' -- on nip02.follow("\<pubkey1">); nip02.unfollow(pubkey2); nip02.save() would encode "follow pubkey1 and unfollow pubkey2" …

2026-08-12 21:53, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. An idea, not settled; later
edits are not rebased at all (2026-09-04, under [Follows and list edits](#follows-and-list-edits)).

> oh, no, you'r saying that nmp would need to depend on ALL crates that provide this replaceable event functionality??? nah, that's not gonna fly -- obviosuly! that's the opposite of the design we want!

2026-08-13 06:24, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`.

> send subagents to analyze all of these worst offenders, let's see what's happening, why these things are so big -- even nip29 at 2.4LOC ofr something that is, pretty simple, really, is so big.

2026-08-13 11:31, Codex session `019ffad2-d4c5-7901-9e34-17ebc862225f`.

> but stuff like the nip29 groups -- if the primitives have been built properly anf the nip02 stuff is already done, that stuff should literally be a couple of lines of code, right? that should be absolutely trivial

2026-08-14 17:30, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`.

> ok, that makes sense; why wasnit it done that way from the get-go? why was nmp base crate involved in crate-specific stuff?

2026-08-15 09:37, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`. An agent had explained that
protocol features were moving out of the base crate into their own packages.

> it's an implementation difference that should be fucking ironed out! nip25::react and all the other shit should be able to take the engine and do the publishing for the full experience

2026-08-17 21:09, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. Changed by the entry
below.

> … capabilities (if by that you mean nip29, nip02) shouldn't be determining the author themselves, that's not DRY, nor SRP, it should be the underlying mechanism (event builder I guess?) that does that; not redoing the same fucking code in a million places. like on swift it could be nmp.follow(bob, as: alice) or nmp.follow(bob) (follow with the current account) …

2026-08-17 21:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> "Reacting inside a NIP-29 group breaks." => THAT'S TRUE -> WE NEED THESE EVENTS TO ALSO PROVIDE A NON-BATTERIES-INCLUDED-WE-WILL-PUBLISH-FOR-YOU. The publish function should be just a nice wrapper on the primitive that only constructs the event and returns it.

2026-08-17 21:34, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`, answering an agent
that found a reaction published by a reactions crate could not also carry a group's `h` tag. This
changes the 21:09 entry: the primitive only builds the event; publishing it may be a wrapper on
top.

> "Every capability publishes" => jesus, that's not to be taken literally....

2026-08-17 21:35, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> I want nip29, don't fucking cut it

2026-08-19 09:08, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> just because something doesn't have, seemingly, external consumers, doesn't mean it should be cut

2026-08-19 09:08, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> … let's ensure that, just because today's it's not implemented in this way (SPECIALLY because its not implemented this way!) that the spec does gather that we want signing to go through one door instead of being something that each part has to figure out.
>
> Let's ensure that the spec also captures that we want stuff like a crate that is able to provide this nip02.follow(bob) or nip29.bookmark_group('groupid', ['relay1']) / nip29.bookmark_relay('relay2') and the antagonist .unfollow, .unbookmark_...() and other fucntions like that, or nip65.add_read_relay() or blossom.add_media_server('https:///...') and that building this functions should be built using primitives of the delta publishing thing that captures the intent and then each module (nip02, nip65) can navigate *how* to apply these deltas.

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. The "delta publishing" part is
changed on 2026-09-04 (see [Follows and list edits](#follows-and-list-edits)).

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, but primitives should be carefully designed instead of, for example, having many different ways of construting an event.
> …
> or perhaps, for example, nmp-reactions crate provides a nice: reactions.react(event, "👍") with perhaps an optional `, as: mySigner` and with automatic publishing or it could also be reactions.react(event, "👍").as(mySigner).publish()
>
> but this react function wouldn't roll it's own functionality, all it would be doing is packaging the right primitives
> …
> again - this is all just pseudocode, I'm just making a few points

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> "Kind 10009 belongs to NIP-51, not this crate"
>
>
> NO! bullshit! there MUST NOT BE A NIP-51 CRATE

2026-08-24 13:43, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, rejecting an agent's move of
kind 10009 out of the simple-groups crate. Changed on 2026-11-02 (quoted under
[Follows and list edits](#follows-and-list-edits)): there is a `fava-nip51` list primitive; kind
10009 stays with simple groups.

> "NIP document numbering does not define crate boundaries." => fucking tattoo this shit on the fucking agents.md

2026-08-24 13:45, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. The quoted sentence is an
agent's; the user adopted it as a rule.

> you said "because it is a replaceable provider contract"
>
> but if the app chooses to use this crate, they are buying into the crate owning that replaceable provider stuff; so they shouldn't need to know about the internals of how the crate works inside of fava

2026-08-29 16:45, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`.

> but why can't simple groups say "when a 10009 event is edited, call these functions" or something like that? I don't get it

2026-08-29 18:21, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. An idea for the first Fava's
edit handlers, not settled.

> to be clear, even without fava-standard or anything like that, fava-simple-groups should be the only one in control of saying "10009 edits? I got them" -- is that what you're saying or are you just saying "move the coupling from fava-builtin-codecs to fava-standard"?

2026-08-29 18:42, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`.

- An agent asked, for the first Fava's edit handlers, whether an app enables a protocol crate's
  handling explicitly or the crate registers itself when it is linked, and whether registration
  takes an opaque value; the user selected "Self-registration on link" and "Opaque capability
  value" (2026-08-29 19:05, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`). Changed by
  the 23:22 entry below.

> … well this is obviously stupid and makes fava aware of fucking simple groups... fava shouldn't know simple groups crate exists or shit like that

2026-08-29 19:06, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`, answering an agent's sketch
in which the `fava` crate listed the protocol crates it ships.

> Ok? I still don’t quite get it; can’t when the app calls something like save_simple_group()… the edit intent save the kind number that function affects? …

2026-08-29 23:08, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. An idea, not settled:
an edit records the kind it affects, and the handler for that kind applies it, also after a
restart.

> Yes. Should we have some way of making simple groups fail loudly when something attempts to use it but the fava builder hasn’t called that with_thing? Such that if an app forgets that part it becomes obvious that things won’t work?

2026-08-29 23:22, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, agreeing to an
agent's proposal that an app enable simple groups' edit handling with
`Fava::builder().with_simple_groups()`. This changes the 19:05 selection of self-registration.

- An agent said enforcing a forgotten `with_simple_groups()` call at compile time was not worth a
  type parameter on the builder; the user agreed: "No, not worth it." (2026-08-29 23:24, Claude
  Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`).

> mention in spec the idea of higher level order builders like
>
> let article = fava_article::new()
> article.title = 'my article'
> article.content = 'nice one'
>
> fava.publish(article)

2026-09-03 08:21, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. An idea, recorded as
one.

> … The MVP should be able to satisfy the requirements of ~/Work/mosaico project
>
> * 1 relay
> * nip-29 support
> * multiple keys signing events
> * no nip42 support needed
> * reactive queries …

2026-09-03 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Sent again on 2026-09-04 07:06. Changed on 2026-09-06,
when the user asked to remove the Mosaico MVP and every mention of Mosaico ([Product](product.md)):
the list scopes nothing; NIP-29 support stays wanted for its own sake (2026-08-19).

> … optimize for a great DX/DSL with minimal boilerplate (but without recurring to packages that just pack the boilerplate, for example in fava v1 the agents just build a fava-*-standards packages that just packages the boilerplate so that it wouldn't show up, but just because we put all the boilerplate in a single place that forces the dev's hand completely, that just moves the boilerplate from A to B. We still want developers in control. …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The same message asks for a
design covering "simple groups support" and "following/unfollowing".

> * signer encryption, nip46 support are not to be done yet …

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. *Adjacent*
(accounts): parked. It constrained protocols: nothing could read or write a list's encrypted
items (see the 2026-08-12 09:35 entry below). Changed for encryption by the next entry.

> we need to add nip04/nip44 encryption/decryption support to signers

2026-11-02 08:36, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`. *Adjacent*
([fava-signer](signer.md)): signers gain NIP-04 and NIP-44 encryption, so encrypted list items
can be built on them; the lists themselves are not yet designed.

### Composing protocol values

> why wouldn't an app just use the normal live query shape as it does for everything else instead of using group_discovery_demand ? I'm not sure I follow

2026-07-29 11:44, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> can't the crate provide like a demand filter or something like: engine.observe(nip29::discover(... some conditions ...)
>
> the reason I ask this is that we made composable queries very much for this kind of case, for example a normal approach would be "give me all nip29 groups where I'm a member of" …

2026-07-29 11:48, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> couldn't we do like group_query = nip29::query([ relay1, relay2 ]) and then use the LiveQuery(group_query.groups_where(nip29::member_is($currentPubkey))  etc etc?

2026-07-29 11:54, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. An idea, not settled.

> kill group_discovery_demand obviously

2026-07-29 11:55, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> this is obviously nonsensical, right? https://github.com/pablof7z/nmp/issues/155 why would nip-25 have too many requirements? is a fairly straightforward eventbuilder, right?

2026-07-29 13:26, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> I mean that crate can provide some syntatic sugar on top, sure, but it should be an insanely straightforward thing, right?

2026-07-29 13:26, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> btw, tagging events should be a primitive that the eventbuilder provides, so that Nmp can provide proper tagging, like "a" tagging, "e" tagging, tagging the "p" author of the previous event, leaving relay hints; all that stuff shouldn't be up to each app to figure out …

2026-07-29 13:27, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Adjacent*
(publications): a protocol value is tagged through the builder's one tagging door.

> … 6. can't NMPRelayScope get its own engine somehow? instead of having to pass `engine = nmp` around all the time couldn't we do something like NMPRelayScope(nmp).on(....)
> …
> 10. group.publish, also taking engine, and authorPubkeyKey is stupid, same concept: should just use the active signer by default or accepts a signer when it will be signed with something else. …

2026-08-12 11:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, reading an agent's
Android and iOS guides.

> … 6. Wouldn't nmp.groups() mean that we need to make nmp aware that there's such a thing called "groups"? Or because we are packaging the binary with the features we want during`nmp prepare` (or whatever it ends up being called) we can actually do that without coupling nmp core with nip29 (and other crates, nip29 is just an example; we want to avoid having to pass around engine = ... in a million places beyond nip29 obviously) …

2026-08-12 11:37, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. A protocol crate's calls
should not each need the engine passed in ([Requested, not met by master](#requested-not-met-by-master)).
`fava_follows::follows` takes `&Fava` and runs under the scope of the subscription that holds it
([fava](fava.md) A31, A38).

> … 8. I think we are still not aligned here; the groups.observeAll() should just be, mostly, a wrapper around nmp.observe(), using the LiveQuery stuff. …

2026-08-12 15:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`.

> what if we want to do a list of all the group's metadata of the people I follow's that have saved the group (with relay) in their 10009 event? how could that be constructed by an app? the tag in 10009 is [ "group", \<group-id>, \<relay> ]

2026-08-12 15:34, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`.

> yeah, I think the output of a live query that gets fed into another reactive query needs more richness than just "extra tag x" -- more like a map/reduce style? for example kinds:[3], authors:[$currentPubkey] might come (and does come) with broken pubkeys like [ "p", "_@f7z.io" ] from broken clients

2026-08-12 15:52, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Adjacent* (live values).

- An agent asked the user to confirm five choices: normal apps use friendly domain helpers while
  advanced apps can inspect and compose the underlying live query; asking for the groups some
  people saved authorizes reading the relays in their kind-10009 entries, subject to normal relay
  policy; malformed values are left out of typed results but stay visible through diagnostics;
  who contributed a value is kept and exposed where meaningful, for example who saved a group;
  and a session change becomes active only after the app's save succeeds. The user answered "YES"
  to each (2026-08-12 16:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`). Who saved a group and the
  diagnostics are not met by master ([Requested, not met by master](#requested-not-met-by-master)).

> the design should allow for crates like fava-simple-groups to provide DSL that turn into Query, for example simple_groups::bookmarked_groups_by(fava_follows::followed_by(fava.current_pubkey())) subscription that says "give me metadata, admin list and members list for those groups"
>
> and simple groups would be able to provide some form of wrapper so that the events can be mapped like I think fava v1 had some way of mapping a kind 39000 (nip29 metadata event) so that the app can do on the resulting metadata stuff like print(metadata.name) …

2026-09-03 22:04, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> EventBuilder::new(1).tag(["p", bob]) =>
>
> consumers shouldn't tag things this way -- see if you find in tmp/ conversations how I explained that we want stuff like .tag(event) or .tag(author) or .tag(article) such that proper tagging can be applied …

2026-09-04 19:21, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (publications).

> … I want the minimal boilerplate possible for an app to be able to do stuff like the following (pseudocode!)
>
> fava.subscribe(Query({ kinds:[9999], authors:[ fava_nip02::followed_by([ fava.session.current_account() ])])
>
> or something like
>
> fava.subscribe\<nip29-kind-39000-class>(fava_simple_groups::group_query(kinds: [MetadataEventKind], authors: fava_nip02::followed_by([fava.session.current_account()]))) …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Pseudocode, as the user says.

> and this DSL still allows for the reactive queries pattern, right?
>
> let sub = fava.subscribe(fava.query().kinds([1], authors: [ nip02::follows_of(fava.currentPubkey()), nip02::follows_of('someotherpubkey') ])

2026-09-07 09:48, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> … let's also $simplify and make things in a single $cohesive verb that fava-sign, fava-publications and all this shit receives for scoping things like:
>
> fava.scoped({ with_account: 'bobsPubkey' }).publish()
>
> fava.scoped({ with_account: bob, use_cache: true, use_relays: true, relays: [relay1, relay2] }).subscribe(fava.query({ kinds:[0], authors: [fava_nip02::follows_for(bob)] }) (this scope applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and fava_nip02::follows_for. …

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent* (scope): a
scope reaches the query a protocol crate builds inside a subscription; scoping, relays included,
is one verb shared by publishing and subscribing (A13). The parenthesis changes the user's
2026-09-07 09:53 agreement that nested queries keep their own scopes (quoted in
[fava-scope](scope.md)); the later statement holds; `follows` meets it ([fava](fava.md) A31, A38), and the other protocol reads do not yet
([Requested, not met by master](#requested-not-met-by-master)).

> … does that mean that in something like
>
> let follows = fava_follows::follows(&fava, me);             // Live\<BTreeSet\<PublicKey>>
> let reactions = fava.subscribe(Filter::new().kind(Kind::Reaction)).authors(follows);
>
>
> if I follow someone new the subscription for reactions does not get resubscribed automatically?

2026-09-10 21:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (live
values): a follow set feeding another subscription follows every change.

> that's a lot of boilerplate...
>
> I wish it were something more like
>
> follows = follows(&scope, scope.current_account) // scope.current_account is a live query such that if I change the currently logged-in account it would use that account
>
> feed = Feed::new(fava.subscribe({ kinds:[1], authors: follows))

2026-11-02, Claude Code session; exact id and UTC time unavailable. Said on seeing today's
`follows(&scope, Live::fixed(BTreeSet::from([me])))`, the `map` to kind-1 filters and
`Feed::new([scope.subscribe(FilterInput::live(filters))])`. A wish in pseudocode. *Adjacent*
([fava](fava.md), [fava-observations](observations.md)). Proposed answer: A28.

> What if alice follows someone outside of the app? We should react to outside follows too

2026-11-02, same session. Answered by A29.

### Follows and list edits

> so there's a few primitives that compose into reading/editing a 10009 event, which obviously shouldn't live in nip29 crate, nip29 crate should just be able to very easily construct them in whatever API it exposes.
> …
> 2. many 1xxxx events allow for using encrypted payloads, for example, keep my list of muted people in the encrypted content) and, importantly, mixing them  (i.e. I might have some encrypted muted people and some public muted people). …
> few caveats:
>
> * existing events can be encrypted using nip04 or nip44 -- I believe both are supported; we should default to supporting both and upgrading any event we find into nip44 (i.e. if we find an old event that has nip04 encryption, when the user .save()s it it uses nip44 encryption).
> * encrypting event payloads is, on its own, a recurring primitive that goes beyond "lists" and should be a reusable primitive (i.e. nip-60 and nip-61 also uses it outside the context of lists).
>
>
> the same primitive should be what following/unfollowing is baked on?
> …
> Obviously, while the app is offline, if I tap "follow", the kind:3 that the app sees (while offline) is the current kind:3 with the new followed person, for the entire app that kind:3 with the new followed pubkey is the best version of that event, it just happens to be that, once we go online we find a newer one, we apply our new followed person to whatever state is there and then publish and that newer state is what the app immediately sees.
> …
> (obviously there's nothing SPECIAL about the kind:3, all this functionality must be provided by the underlying primitives, the follow/unfollow stuff just inherits it for free).
>
> I'm using "save()" as stand-in, I don't know if that should be publish() or something else; all of this is just pseudocode, use your own judgement, don't overfit to my pseudocode.

2026-08-12 09:35, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. Reapplying an edit to a
newer list is changed on 2026-09-04 below; seeing the followed person at once while offline
still holds.

> just fyi, remembered/forgotten groups is a terrible name -- that sneaked in into some issue, but don't use it -- I hate that naming.
>
> let's not go too into YAGNI territory; let's produce a properly architected, properly scoped, reusable/composable set of primitives. …

2026-08-12 09:53, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`.

> … One thing I should point out; we are using kind:3 JUST AS AN EXAMPLE; there's nothing special about it though and we shouldn't only do this for kind:3 -- this is for any replacable event. You keep talking about NIP-02 as if it were special; let's start using a different replaceable event as an example going forward so you really take in that this is a primitive that's underlying to kind:3, kind:0, kind:1xxxx and kind:3xxxx …

2026-08-12 19:03, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`.

> "accept the operation even when its event-composing code is unavailable." --> this is a stupid requirement that IS NOT NEEDED.
>
> revise the 841 shit to ensure there's not fucking retarded YAGNI things that explode the scope and implementation cost. This shit should be so simple! …

2026-08-13 15:56, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. The quoted requirement was
an agent's, for recording an edit whose protocol code is not available; the user rejected it.

> … This is a made up thing, if editing an event that has encrypted content and the app says "add this encrypted tag to it" and the signer has no encryption support fucking obviously we can reject immediately, if the app says "add this tag unecrypted" we dont fucking need to read whats in the content; we just add the fucking tag and that's it …

2026-08-13 16:16, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. A public edit leaves the
content as it is.

> … just an empty event (i.e. in the case of a .follow() it's just a new "add [ "p", .... ]" on top of an empty set) -- obviously that's encoded by the nip02 crate (i.e. each crate decides what "theres no event yet, add "follow \<pubkey>" to that" -- if later we find that there actually was an event in that coordinate in the relay just the normal path works so it adds the follow in that new best-known version.
>
>
> Just as a reminder, kind:3 is just ONE example, this is NOT just about kind:3. …

2026-08-14 07:02, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`, answering an agent's open
question: how the very first contact list or group list is created when none exists yet. Met by `FollowList::new().follow(key)`; `fava-simple-groups` has no list-editing helper yet, so the group list has nothing to meet.
Adding the follow to a newer list found later is changed on 2026-09-04 below.

> reconciling an existing kind:3 with adding a follow (i.e. a new p-tag) is literaly not more than pushing a fucking new item into an array and perhaps walking the previous array or something; spawning an os thread for what should basically be a existingTags.push(...) IS FUCKING RETARDED!

2026-08-15 07:01, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`.

- An agent recommended deleting a follow-specific action wrapper and its own statuses, and returning
  the ordinary publication result from `follow`; the user agreed: "ok, so I guess this is a good
  idea and I agree with it?" (2026-08-15 09:39, Codex session `01a004ac-cef7-7510-9b86-60f16261e891`).

> I still want all the stuff, cross platform, delta based publishing (i.e. "follow bob" example), but the current codebase is severly broken

2026-08-19 19:35, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Changed on 2026-09-04 below.

> ContactListError is absolutely retarded: "A typed refusal for an invalid event-level boundary before NIP-02 row decoding begins."
>
> so it's an error at the event level BEFORE nip-02 decoding starts... ok? so it's an event level error? and how is that remotely related to contact list/nip-02 then? that would be at a lower level type of error... or are we going to literally have a single error for every event type? GroupMetadataError, ShortTextError???? this is absolutely stupid
>
> anything "Evidence" is a terrible name. Super generic bullshit. like "state" …

2026-08-23 21:34, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> ok, but why wouldn't the BookmarkList not already have that -- isn't that like an obvious DSL that would improve DX?

2026-08-25 15:39, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. An agent had shown that a
bookmarks crate offered typed edits but no typed read of the list, so apps walked raw tags.

> 1. anything that requires an app calling `.materializers` is a failure -- just fyi.
>
> 2. let write = fava.by(my_public_key).publish(edit)?; => the `.by(my_public_key)` is OBVIOUSLY completely unnecessary, right????
>
> 3. `bookmark_event` should just receive an event object, from like an observer or something -- only a single fucntion, regardless of replaceable or not.
>
> 4. no to `BookmarkListEdit` -- I think the add/remove is good enough I think.

2026-08-25 15:48, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, on an agent's bookmarks API
proposal.

> ContactListRowEvidence? huh? didn't we say we were going to call things FollowList and that `Evidence` was completley banned as a name anywher?

2026-08-26 12:22, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Also typed in Claude Code
session `918a383f-7ed5-4cce-a9c6-395c7915c3d4` at 13:25.

> add the edit parts where we can save stuff like let follow = bob.follow(alice); fava.publish(follow) and if we find in relay3.com a newer kind:3 bob had published we can add alice's pubkey to THAT newer event and publish it again to all the relays we had intended to publish, including the created_at mgmt stuff

2026-09-03 08:24, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Changed by the next
entry.

> the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate -- we can just construct the event change on top of the best-known version at the time of publishing and hope for the best

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. This changes the reapplying of
an edit to a newer list (2026-08-12, 2026-08-14, 2026-08-19, 2026-09-03): an edit is built on the best-known
list when published, and not rebased later. This holds now.

> 1. lossless list-edit conflicts => out of scope …

2026-09-07 10:12, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, answering an agent's list of
remaining wrinkles.

> lets' design a list crate that other list-based crates can use as a primitive.
> …
> so maybe it would have something like fava_simple_groups::List::new() that would be built ontop of fava-nip51's primitive, so that not all lists need to implement the same things over and over like .add_item(\<tag>, encrypted: bool) .remove_item(\<tag>).
>
> for example simple group lists is for listing either groups or relays, so fava-simple-groups' list might have .add_relay("\<relay>") .add_group("\<group-id>", "\<relay>")
>
> or for example fava-mutes would define a list struct with .mute_pubkey(\<pubkey>, encrypted: bool) which would use fava-nip51's .add_item(["p", \<pubkey>], encrypted), .unmute_pubkey
> …

2026-11-02 11:56, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`. The full message is
in [fava-nip51](nip51.md). This changes the 2026-08-24 "there MUST NOT BE A NIP-51 CRATE": list
semantics are one crate, `fava-nip51`, and each list concept's crate builds its typed list on it.

### Simple groups

> obviously it needs to have the h tag before its signed; and ideally apps don't need to carry the h tag and the target relay where it needs to publish; ideally it's integrated into however apps read from the livequery for a groups's messages

2026-07-28 15:37, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> 'foreign kinds'???? there are no "foreign" kinds …

2026-07-28 15:39, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. A group carries
events of any kind. The rest of the message is a paste placeholder.

> about nip29: sure, at the gate level, but for the app this needs to happen automatically; i.e. the app shouldn't say "publish to group x, relay y", it should create a "group" object like we've seen before and group.publish(event_builder_stuff) would take care of adding the h and publishing to the correct relay. …

2026-07-28 21:19, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> … 3. nmp doesn't know what 'remove user from group means', but nmp-nip29 crate does and must provide the group.publish.... group.remove_user.... group.join_request... -- and no, it's not "additive" in the sense that we can avoid shipping it during this current effort; it's IN SCOPE. …

2026-07-28 21:46, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> yes, file both, for sure, and the 9xxx group ops need BDD scenarios for the nmp-nip29 crate, right? …

2026-07-28 22:43, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Adjacent*
(verification): the group moderation and membership events are covered by scenarios.

> yeah, one thing though; I want to be able to provide multiple relays as part of a single group, since a group can, sharing the same h group id, be present in two relays. …

2026-07-29 11:00, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. A group context selects several hosts (A9).

> … 2. ideally the app is able to peek into what events came from what relays … nip29 has special mechanics here though because the 39000 metadata event, for example, is "replaceable" but would be signed by different pubkeys, so the app would receive both; I think we can just let it up to apps to navigate divergences here on this stuff; we just surface the different versions each relay provides and let the app navigate it.

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> … 7. this is wrong; al that sounds just like an array with extra steps. The distinct meaning of what the relay array means is given by the context (nmp.groups(on: ...) vs nmp.publish(to: ...)) …
> Refusing emptiness, canonicalizing & deduping should belong in lower layers (i.e. it doesn't make sense to canonicalize and dedup both at the nmp.groups() and at the nmp.publish() and everywhere else that takes an array of relays; it belongs in a lower level primitive where REQing and EVENTing converge). …

2026-08-12 15:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, on an agent's proposed
wrapper type for a group's relays. The 2026-08-24 20:07 choice below makes a group value hold at
least one relay by construction.

> … nip29 crate wouldn't even see the event until all those things are true, right? so why even mention them explicitly? are you expecitng to need to do ANY of all that shit explicitly to implement this? …

2026-08-12 21:16, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. An agent had said a kind
10009 is used only after ingestion verified it and the store chose it as current. The NIP-29 crate
does not repeat those checks.

> nip29 shouldn't have a RelayScope -- we had already concluded that RelayScope was basically just an array so a simple array should be used -- didn't we agree on that? …

2026-08-17 18:50, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`.

> … the app says groups = nip29::group.on(['relay1', 'relay2'] (or whatever the actual code is)
> groups.publish(\<some-event-goes-here>)
>
> groups.publish is nip29 code, underlying the crate will add whatever h tag, and say "nmp, publish this event to relay1 and relay2" …

2026-08-17 20:02, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`, answering whether
NIP-29 destinations are automatic or explicit.

> We currently have the simple groups, the name that it uses for symbols is just groups. And I think that's too confusing. Um, I think we should exclusively use simple groups terms. …

2026-08-24 08:08, Claude Code session `cce992c3-cea6-4ec2-8bd3-19499ef52426`. See A10.

> Obviously, clean break, no backwards compatibility, bullshit, or anything like that

2026-08-24 08:09, Claude Code session `cce992c3-cea6-4ec2-8bd3-19499ef52426`.

> I've heard there are still things using "Group" incorrectly; so you didn't catch it all?

2026-08-24 09:29, Claude Code session `cce992c3-cea6-4ec2-8bd3-19499ef52426`.

> you should send haiku agents to grep for 'Group' | grep -v 'SimpleGroup' or something like that and ensure that any matches are not wrong (if there are any)

2026-08-24 09:30, Claude Code session `cce992c3-cea6-4ec2-8bd3-19499ef52426`.

> … SAME MISTAKE?! Again?!!! The simple group crate has NOTHING to do with validating queries!!! So why would it have an error for it?!!

2026-08-24 18:40, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, on a reviewer's approval of a
simple-groups error that wrapped a query error.

> yeah, B is the OBVIOUS answer.
>
> btw, the read and write limits are compltely made up and arbitrary; not that I have anything against them other than the fact that they are made up; if it's kind of a shortcut because there needs to be some limit then I'm ok with that, but they are quite made up.

2026-08-24 20:07, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. An agent asked whether a
group value may have no relay (A) or must have at least one relay by construction, taking a first
relay and any further ones (B). Construction retains at least one selected host (A11).

> … 2. its kinda yagni tbh
> 3. kind-blind prepare, yeah, I guess so -- if you mean that it's able to "prepare" any event kind to publish in the relay …

2026-08-25 16:53, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, answering an agent that asked
whether a group value should collapse duplicate relays (2) and whether preparing an event for a
group should work for any kind (3).

> A2. B1, C2

2026-08-25 18:38, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. The options were in a pad; the
session's agent messages show A1/A2 as accepting an empty group id versus refusing it at
construction, so the user selected refusing it. B and C are not recoverable. See A11.

> that 4096 query cap; that's not part of simple-groups crate, is it?

2026-08-26 11:51, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> then it shouldn't be in this document -- it has nothing to do with simple-groups -- simple-groups wouldn't even know about it, it just knows that Query might fail with QueryError and that it will forward it as-is to the app, correct?

2026-08-26 11:52, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> huh?! requires a limit?! why?!

2026-08-26 12:04, Codex session `01a03dec-d687-7db3-a93b-0530618ea07d`, on an agent's statement that
a group content query needs an explicit result limit.

> no, no hash out -- this is outright WRONG -- remove it

2026-08-26 12:04, Codex session `01a03dec-d687-7db3-a93b-0530618ea07d`.

> that's a broken design then -- an event should be able to exist in multiple groups -- how could the dsl/api/architecture support that? $high-level

2026-08-26 12:06, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`, answering an agent that said
one event goes to one group, so two groups need two events.

> can't simple-groups like "extend" the EventBuilder thingy?
>
> like I imagine:
>
> let group1 = simple_groups::new('group1', [relay1])
> let group2 = ...
> let myPost = EventBuilder::new(kind(1))
>    .simple_group(group1)
>    .simple_group(group2)
>
>
> and perhaps then to publish it'd be:
>
> simple_groups::publish(myPost)
>
> and the two group1, and group2 objects would be seen and pbulished to the right relays? obviously simple_groups::publish() would call to fava::publish but it would use the .to_relays() thing.
>
> or perhaps even better if .simpleGroup() in EventBuilder would force an append of "publish to relay1" and then the second one the same, append a "publish to relay2"
>
> such that fava::publish(myPost) would not even require the .to_relays()
>
>
> obviously this doesn't mean that eventbuilder crate knows about simple groups -- the simple groups crate would like "add" functionality to event builder crate -- I don't know if there is such a concept in rust.
>
>
> these are just ideas

2026-08-26 12:20, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`. An idea, as the user says.

> no, after simple_groups it must remain an event builder -- why does it need to turn into a wrapper? what other alternatives can you think of?

2026-08-26 12:26, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`, answering an agent that said
a simple-groups wrapper was needed because the builder dropped delivery relays. Sent twice.

> ok, yes, that's what I want …

2026-08-26 12:39, Codex session `01a03df0-3ebc-7b82-97f3-f660b1d179e4`. An agent explained that
relays added to a builder (`builder.publish_to(relay1)`) are kept by the library as delivery data,
outside the signed event, so the same signed event goes to each relay; the user agreed.

- An agent proposed that adding a simple group to an event builder return the builder or the
  existing generic relay-route error, with no simple-groups error of its own, since that bound is
  its only refusal; the user agreed: "yes" (2026-08-26 14:08, Codex session
  `01a03df0-3ebc-7b82-97f3-f660b1d179e4`).

> or maybe should the other modules be public and not re-exported? or maybe a mix? definitely having both fava_simple_groups::management::create_group and fava_simple_groups::create_group isn't right. …

2026-08-27 11:12, Codex session `01a042e6-f7e8-7b51-a63c-b95bc82ec1cb`.

> ok -- what about from_relays? shouldn't that just be new or something? or is there no standard on this things?

2026-08-27 11:22, Codex session `01a042e6-f7e8-7b51-a63c-b95bc82ec1cb`. An agent answered that the
spec then in force named `from_relays`; the user set the goal:

> fix it completely (no backwards compat)

2026-08-27 11:30, Codex session `01a042e6-f7e8-7b51-a63c-b95bc82ec1cb`.

> … whatever registers that as a caveat should get rid of it -- it shouldn't be said either yes or no.

2026-08-27 17:55, Codex session `01a0430e-a61c-7293-b617-04218a21b214`. The caveat, quoted by the
user from an agent: that repeated `h` tags are the library's publication contract and a
third-party NIP-29 relay may not treat one event as admitted to two groups.

> 1. Event builder should have a way of taking a raw unsigned payload. That’s for sure but independent of this.
> 2. Simple groups should return the event builder. Yes. That should likely be the norm. Mutation is normally desirable until the very last moment where we need to sign the event
> 3. Nip29 should be appending the relays it wants to publish to and have those in the event builder. The .to(relays) at publish time must not be necessary.

2026-08-28 04:23, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`, on what a simple-groups
constructor returns. See A13. Point 2 does not say whether the earlier `group.publish` wrapper
(2026-07-28, 2026-08-17) stays on top of the builder; see A1.

> … => NO
>
> this violates the "don't over-validate things" -- if the developer calls it like that just send it to the relay like that --- minimum validation

2026-08-28 12:57, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. An agent asked approval for a
check refusing empty user lists and oversized inputs before building or publishing; the user
refused.

> `group post \<content> [--kind \<kind>] => kind can't be optional -- otherwise we're giving preference to some content kind on nip29 groups when no content kind should be treated special

2026-08-28 13:01, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. Said of a REPL command; it
holds for the crate: no content kind is special in a group.

> so invite could perfectly not include it and it would be picked up like any normal event builder when it publishes, right? I'm pretty sure it doesn't belong there

2026-08-29 18:30, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, on an invite builder
that took the author's key.

> of course eventbuilder shouldn't pin any fucking author on new() -- it should work exactly like on ReplaceableEventEdit -- there's literally zero reason for it to behave differently -- is there?

2026-08-29 18:33, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, as a proposal
command's arguments.

> None of they should pin the author; at least I don’t think either should do that. Is there a reason they are pinning the author explicitly?

2026-08-29 23:54, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, about the NIP-02 and
bookmark crates' builders.

> … does it talk about precisely how nip29 publishing can go and be part of multiple groups such that a user can say what defines "group1" from their perspective? …

2026-09-03 11:22, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> … * routing is always automatic *unless* the app specifies relays explicitly: fava.publish(builder.with_relays([relay1, relay2])) or fava.subscribe(Query(\<filter>....).with_relays([relay1, relay2])) …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (publications):
relays named for a publication travel with the builder. See A13.

> … if we stick to Query::new() regardless, can't we do like Query::new().scoped( { relays: [1, 2] })
>
> so that we can do like
>
> fava.scoped({ relays: [1, 2] }).publish(builder) ?
>
> I'm just suggesting stuff, I'm not saying these are good ideas

2026-09-07 09:41, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An idea, not settled.

> … about nip29 previous tags -- skip them for now entirely.

2026-09-07 10:22, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> can't the scope have a live list of relays instead?

2026-09-17 11:21, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. A reviewer had found that a
planned change of fava-scope would drop the live relay sets simple groups used, so a group list's
relay demand would no longer follow the list. Changed by the entries below.

> Simple groups crate would have to listen for changes on the list, on the on the handler or whatever. Couldn't just fava handle do that, and that's it?

2026-09-17 11:41, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

> … No exceptions; this is simpler, stop trying to be so fucking clever! if a thing is still running, it reacts to changes in the live relays, if its not live, it doesnt; stop trying to be so clever and adding exceptions to things

2026-09-17 14:44, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. *Adjacent* (scope), rejecting
an agent's timing rules for live relays.

> ok, this is not fucking worth it; let's remove capability of live changing relays and simple groups should just not support that either

2026-09-17 15:01, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, after an agent asked the user
to approve a reversal rule for applied defaults. This changes the three entries above: relays given
to an operation are fixed, and simple groups do not follow a changing relay list. This holds now.

> I want the simple version; whatever is the simplest, no live relays can be specified, do you fucking understand?

2026-09-17 15:06, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

### What a protocol crate checks

> THE AAMOUNT OF COMPLETE BULLSHIT CHECKS THAT YOU ARE TRYING TO BAKE IN INTO A SINGLE CRATE THAT SIMPLY SHOULD IMPLEMENT "SIMPLE GROUPS" LIKE SIGNATURE VERIFICATION, ID CONSTRUCTION, FULL EVENT SIZE, NUMBER OF TAGS, CURRENT PHASE OF THE MOON, WEHETHER THE MOON LANDING IS REAL OR STAGED, WHETHER HTERE'S A REALITY OR WE LIVE IN A SIMULATION, FOR FUCK'S SAKE THIS IS AN ABSOLUTE DISASTER OF SRP VIOLATIONS!!!!

2026-08-24 13:34, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> the whole point of composition is that these higher level crates compose on the primitives and are SIMPLE! they dont need to reinvent the fucking wheel!!! if an even comes to them that's fucking it, it should be decoded, we are not going to check in this crate "is this signature fucking valid?", oh what's the hash of the event, oh no! it doesnt match what I expected! Oh no! it has 6 tags, oh my god, the humanity! we can't have more tha 4 tags!!!! …

2026-08-24 13:37, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> ANYTHING THAT IS NOT WITHIN THE CONCERN OF FUCKING NIP29 IS OUT OF THE FUCKING CONCERN OF THIS FUCKING CRATE ARE YOU FUCKING INSANE?!?!? HOW IS THAT NOT FUCKING OBVIOUS!??!?!??!?!?!!

2026-08-24 13:38, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> … This is SO fucking obvious, you better fucking generalize the fuck out of this to ANY other crate; yes, I want fucking SRP and composition and proper fucking software engineering, not fucking every single crate reinventing electricity, atoms, the sun. Each fucking crate should concern itself with what it fucking does, not with the rotation of the axis of the fucking earth!!!

2026-08-24 13:40, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, answering an agent's rule:
"Public family decoders may accept ordinary Event/EventValue primitives and decode only NIP-29
meaning; they do not verify trust, ids, signatures, or generic bounds."

> tkae a fucking look at the insane state of this pad dude, … realize the INSANITY of how complex something that should be simple has become due to the INSANE AMOUNT of fucking bullshit, complete harmful stupid validations …

2026-08-24 13:53, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> … shit validating stuff that is outside that crates' domain and stuff that is completely yagni validations -- always err on the side of validating LESS than OVER-validating …

2026-08-26 12:52, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> absolute bias towards validating what is strictly necessary.
>
> validating if an event has the right nostr signature is important for the protocol.
> validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them (i.e. if a kind:3 has tags [ ["p", "pubkey"], [ "chocolate is nice!" ], [ "p", "relay1.com" ], [ "p", "pubkey2" ] ] and content "I like fruit", if we need to read from the crate that implements support for follows (fava-follows) the list of pubkeys followed by that event we would see "pubkey", "pubkey2"; if we need to add a new puybkey3 we would write the event as-is, with all the stuff we don't understand or that is broken and just append the pubkey3 p-tag.

2026-09-03 08:14, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> in the mean time; $openspec-propose via a subagent to modify the simple groups new thing to take just a fucking string and a relay string
>
> the normalization better not be coded in the simple groups; simple groups should obviously know nothing about how to turn the url it received to the relay url -- that belongs wherever is curreltny being done -- $simplify $cohesive $karpathy-guidelines

2026-09-30 14:14, Codex session `01a0f256-4726-7020-b8c7-d2b56c07d1e2`. Constructor input
simplification, with URL conversion kept under its existing owner. This does not withdraw the
settled requirement for a group context with multiple selected hosts and separate host states.

> so the api would then be simplegroup:new("id", ["relay1"]), right? always an array, right?

2026-09-30 14:33, Codex session `01a0f256-4726-7020-b8c7-d2b56c07d1e2`. Clarifies the earlier
constructor request: relay strings always come as a collection, for one or several selected hosts.
The agent's scalar-only proposal is replaced.

### Requested, pending simple-group implementation

- An operation's settings reach protocol queries nested in its filter fields. The user's
  2026-09-10 requirement is implemented by ordinary `LiveQuery` values ([fava](fava.md) A31,
  A38); the simple-group helpers use that same primitive.
- Who saved a group is kept and exposed: an agent's choice the user answered "YES" to
  (2026-08-12, NMP). The simple-group mapper returns `(saver, group)` pairs (A7).

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent ([fava-scope](scope.md)): explicit relay work is additive unless an exclusive set is supplied;
exclusive work consults no routers. fava-scope owns selection and read admission projections.

> this should be implemented in fava-nip19, not on fava-primitives; and it should support ALL fucking encodings... not just a couple.... ffs

2026-10-26, current Codex conversation; exact session and UTC time unavailable. The NIP-19
codec boundary and complete format support are specified in [fava-nip19](nip19.md).

> it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like

2026-10-26, current Codex conversation; exact session and UTC message time unavailable.
*Adjacent*: protocol construction returns the builder owned by
[fava-event-builder](event-builder.md).

> do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes so basically I would log in, a subscription starts and remains open pulling the kind:3 of that pubkey and mapping it to the p tags basically so sub2 is a kinds:[1] and authors has all the pubkeys tagged in the kind:3 retrieved

> this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!

2026-11-03, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is unavailable. The first message asks for a
subscription whose filter field is another subscription's mapped, live result; the second puts the
mechanism at the primitive level, with `fava-follows` as a DSL over it. `follows` is that DSL ([fava](fava.md) A31).

### Simple-group publishing and state authority

> to publish we could do:
>
> Q1.
> group.publish(&fava, event_builder).start() -> instead of an .simple_group(...) in the event builder. It sets the h tag (if it wasnt set), and calls with the appropriate relays function so it publishes to the correct relays
>
> no need to change fava.* with simple groups functions
>
> Q2. A, trust what the group's relays return.
>
> Q3. B, for now; we'll need to revisit this.

2026-11-09, Claude Code session `2d8c4ab5-3119-4060-b120-6b5022b24451`, transcript location
517; exact UTC message time unavailable. Q1 changes the earlier event-builder extension and
delivery-hint proposals: the group prepares the draft and delegates to ordinary publishing.
Q2 answers whether state needs the relay's NIP-11 `self` key as author; the user chooses to trust
what the selected relays return. Q3 retained the 2026-10-23 exclusive-relay admission rule:
the app's event appeared after a group relay accepted or returned it. The later 2026-11-09
optimistic-read approval below supersedes that restriction. Q3 does not settle how a
single signing key's divergent coordinate versions on different relays meet global replacement
(A17).

> Preserve each relay’s version

> let's agree on what the right design for that fix is; don't yolo/hack it

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The first answers a concrete example: the same author/kind/group-id has t1 only on
relay A and newer t2 only on B. A-only reads must retain A's version; ordinary unscoped reads
remain globally current. The second requires agreement on the generic replacement design before
implementation. The result of a read restricted to both A and B is not yet chosen.

> lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message time
unavailable. Temporarily defers the preceding requirement to preserve relay-specific metadata
versions. The reviewed generic design is retained in
[Deferred relay-specific current versions](../notes/relay-specific-current-versions.md).
The metadata read supplies one selected value for now. Literal last relay arrival and Nostr
event-date replacement differ when an older event arrives later; the intended temporary winner
rule was unresolved until the following clarification. Generic replacement is unchanged.

> latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

> not the coordinate itself... the filter...

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The second immediately corrects "coordinate" to "filter". The user chooses latest
`created_at`, through ordinary filtered queries and existing generic version selection and
ordering. This supersedes the arrival-order reading of "latest relay" above. The protocol crate
adds its kind/ID filter and typed mapping, not a version-ranking or last-arrival rule. Per-relay
version retention remains deferred.

> the limit its up to the caller to establish... update the readme based on the stuff we've discussed and found to reflect the current proposal

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message time
unavailable. Query limits are chosen by the caller. The README is to describe the current
proposal, not to treat an implemented batching helper as the required primary interface.
This documentation request originally left the handle-owned content-read entry point as a
proposal. The subsequent explicit composition execution request below authorizes implementation.

> I kinda like option 2 as a way to not accidentally publish someone else's event with the user keys -- but not sure if there's a lot of machinery involved in supporting that. I don't care about group.publish() supporting publishing someone else's event. doing fava.publish(signed_event).only_on_relays.... would be totally fine

2026-12-06, current conversation; exact session identifier and UTC message time unavailable. An
agent noted that `SimpleGroupPublish::publish` in `fava-simple-groups` taking
`impl Into<EventBuilder>` let a finalized `Event` or `&Event` compile and silently stripped its
`id`, `pubkey`, `created_at`, and `sig`, re-authoring it under the publishing session's keys, and
proposed tightening it to drafts only (`impl EventBuilderExt + Into<EventBuilder>`, option 2). The
user agreed: `group.publish` accepts drafts only, and publishing an already-signed event uses
`fava.publish(event).only_on_relays(...)`.

> decisions 1: yes, make all three per-relay (no group-wide metadata)
> 2. yes, keep event id
> 3. yes, one event per relay/group
> 4. include

> it's ok; we dont need to defend from the relay sending different events for the same group id with different pubkeys; this is a yagni defense -- nip29 already trusts the relay so this is useless

2026-12-06, current conversation; exact session identifier and UTC message times unavailable. An
agent asked four design questions for `fava-simple-groups` NIP-29 state reads: (1) whether
`metadata`, `admins`, and `members` should all be per-relay with no group-wide `metadata` read;
(2) whether all three state snapshots should keep `event_id` alongside `relay_pubkey`; (3) whether
each per-relay read should track one newest state event per `(relay, group)` per state kind rather
than unioning entries across multiple signers on one relay; and (4) whether to include Swift/UniFFI
bindings for all three per-relay state reads and their subscription lifecycle/progress visibility.
The user approved all four and explicitly rejected multi-signer unioning on one relay as YAGNI.
This changes the 2026-11-09 temporary group-wide single-metadata read: all three state reads are
now per-relay `LatestQuery` snapshots carrying `event_id` and `relay_pubkey`. Per-relay retention
of divergent replaceable events signed by the same key across different relays remains deferred in
`fava-events` (A17).

### Optimistic reads restricted to relays

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
unavailable. Approves the shared cache's current intended-relay associations for ordinary
relay-restricted reads. This also changes simple-group reads through the same primitive;
the protocol crate adds no optimistic-publication mechanism. The full request is in
[fava-event-store](event-store.md#optimistic-reads-restricted-to-relays).

### Reactive related-group list and feed

> oh, in the readme and in a showcase I want something like "list of groups {bookmarked,admined} by follows of current pubkey" as well as a "feed of groups {bookmarked,admined,membered} of follows of current pubkey" and demonstrate with real pubkeys (like _@f7z.io and _@fiatjaf.com's pubkeys) that should have people they follow with groups they have bookmarked, are admin of, and/or members of. the DSL to make this happen should be relatively good, so let's make sure we have a proper good primitives to express this composition in a nice way

> implement it all

2026-11-09, current Codex conversation; exact session identifier and UTC message times
unavailable. The second authorizes implementation after the composition discussion, including
the earlier proposed handle-owned content read. It supersedes that proposal's documentation-only
status. The owning contracts and acceptance checklist are in
[Reactive simple-group composition](../notes/simple-group-composition.md).

> to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those

2026-11-09 15:39 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`.
This explicitly selects OR across the requested relationships, rather than requiring overlap.

## Assumptions

- A30. **Reactive attributed composition (2026-11-09, implementation design).** Saved, admin
  and member selectors produce native `(person, SimpleGroup)` query rows. List selection is
  saved OR admin; content selection is saved OR admin OR member. Admin/member reverse discovery
  searches an explicit fixed corpus of enforcing group hosts; it matches `p` rows against live
  people through a generic keyed semijoin, independently of state-event membership changes.
  Metadata left-enriches each row without removing unknown groups. `fava` owns lazy projection,
  union, semijoin, ordered-child left enrichment and immutable child descriptions; `fava-feed`
  owns dynamic content-source lifetimes and paging. The protocol crate decodes and describes
  native queries, with no subscriber manager or local version selection. The detailed contract,
  including upstream discovery scope and unchanged intended-publication admission, is in
  [Reactive simple-group composition](../notes/simple-group-composition.md).

- A1. A protocol crate is not a dependency of `fava` or another owner crate. It depends on the
  owners whose capabilities it uses and composes their existing operations. Event construction
  returns an `EventBuilder` or a typed `EventBuilderExt` convertible into one. The user's 2026-11-09
  `group.publish` prepares its NIP-29 rows and returns the ordinary `fava::PublishBuilder`;
  signing, connections, publication state and delivery remain with their existing owners.
- A2. The current account reaches a protocol crate as an ordinary live set of keys that the app
  derives from accounts. No crate offers its own "current account" input.
- A3. Simple-group event and state reads ask only the selected fixed relays with
  `only_on_relays`. Unstarted helpers return ordinary operation builders, `LiveQuery`, or per-relay
  `LatestQuery` values (A17), so their cache, EOSE, session, and nested-query settings retain
  existing behavior and nothing starts until `.start()`. `fava-simple-groups` adds no methods or
  extension trait on `Fava`.
- A4. `followed_keys` decodes kind 3 only. Any other kind gives no keys. A `p` row whose second value is not lowercase hex of a key is skipped (A5a).
- A5. `FollowList` is the typed kind-3 list on `fava_nip51::List` ([fava-nip51](nip51.md) A11,
  A12; the free `follow` and `unfollow` that returned an `EventBuilder` are deleted).
  `FollowList::new()` is the empty list; `FollowList::from(&event)` edits the list the app passes,
  an ordinary `fava-primitives` `Event`, and forces kind 3. `follow(key)` is `add_item` and
  `unfollow(key)` is `remove_item` of the public `["p", key]` item. It never encrypts: kind 3 has
  no encrypted section here. `FollowList` implements `EventBuilderExt`, so `created_at` stays unset unless the app
  sets it, and `fava.publish(list)` finalizes it as the publishing session, setting the author and,
  when unset, the time, and signs it ([fava-publications](publications.md) A43). The earlier
  `max(now, base.created_at + 1)` stamp was an agent mechanism carried from an earlier question,
  not a settled human requirement, and is withdrawn (2026-10 review): leaving `created_at` unset
  is an ordinary implementation decision, not a human demand needing its own gate. Rows match by
  the nip51 rule (A3 there): `follow` adds only a key with no row, once each, at the end, and
  `unfollow` removes every row for the key, hinted ones too. Content, other rows and their order
  are kept, including unreadable `p` rows. Nothing rebases the edit onto a newer list later.
- A5a. **One matching rule, text not parsed keys (2026-11-02, agent decision).** The old edits
  compared parsed keys; `FollowList` compares text, as the nip51 rule does. The only rows the two
  disagree on are `p` rows whose key is valid hex in uppercase, which NIP-01 does not allow. So
  `followed_keys` and `follows` read only lowercase 64-digit hex: a row the edits cannot name is
  not a followed key either, and every followed key can be unfollowed. Before, `follow(alice)`
  against an uppercase row for Alice added nothing and `unfollow(alice)` removed it.
- A7. `saved_simple_groups(&Event)` reads public `["group", id, relay]` rows of kind 10009,
  returning `(event.pubkey, SimpleGroup)` for each readable row. Each row is a single-relay
  selection; equal IDs on different relays stay separate. Empty IDs and unparsable relays are
  skipped. `simple_groups_saved_by(&Fava, authors)` is the kind-10009 subscription mapped by
  that function, returning `LiveQuery<(PublicKey, SimpleGroup)>`. `simple_group_list(authors)`
  builds its filter, and `authors` accepts ordinary `Values<PublicKey>`, including nested queries.
- A9. A group context selects one group ID across a fixed relay array. All three state reads
  (`metadata`, `admins`, and `members`) are per-relay `LatestQuery` reads in the handle's supplied
  relay order, with no group-wide `metadata` read (2026-12-06 decision 1); preserving divergent
  versions signed by the same key across different relays remains deferred in `fava-events` (A17).
- A10. Types use simple-group vocabulary: `SimpleGroup`, `SimpleGroupMetadata`,
  `SimpleGroupMetadataEdit`, `SimpleGroupAdmin`, `SimpleGroupAdmins`, `SimpleGroupMembers`,
  `SimpleGroupPin`, and `SimpleGroupPublish` (never `"Evidence"` in any type name).
  The kind-10009 wrapper is `fava_simple_groups::List`, the name the user supplied on 2026-11-02.
- A11. `SimpleGroup` is the handle for a group ID and selected relays. A group ID is an
  ordinary non-empty string, retained exactly. The constructor takes
  an ID string and always a nonempty relay-string collection; each URL delegates unchanged to
  `RelayUrl::parse`. The group stores String ID and Vec<RelayUrl>; each parsed selected host
  is retained in the input order. The user's 2026-08-25 answer called collapsing duplicates
  "kinda yagni"; the earlier dedup assumption attributed to an unrecovered B1 option is withdrawn.
  URL normalization remains with the parser.
  It returns the existing `fava_primitives::ParseError`, also used for an empty ID or empty relay
  collection (agent design); at least one group relay was already requested on 2026-08-24.
  The user's selection "A2" on 2026-08-25, as recovered from the agent's options, chose refusing an
  empty id at construction.
- A12. Shareable NIP-19 group references remain outside this implementation. The old reference
  codec was an agent proposal, not an additional user requirement.
- A13. `SimpleGroupPublish::publish(&self, &Fava, impl EventBuilderExt + Into<EventBuilder>) -> PublishBuilder`
  is the publishing operation on a `SimpleGroup` and on a collection of group references (updated
  2026-12-06). The `EventBuilderExt` bound restricts input to drafts (`EventBuilder` and typed
  builder wrappers) and rejects finalized `Event` and `&Event` at compile time, matching
  `fava-event-builder`'s `Publishable` builder bound; already-signed events publish directly
  through `fava.publish(event).only_on_relays(...)`. The collection receiver preserves the
  requested multi-group event through the same operation, without a separate publishing function
  or a new publication builder. This receiver form is an agent choice; the user supplied only the
  single-group example.
- A14. `publish` adds each missing group `h` row, then calls
  `fava.publish(draft).only_on_relays(all_selected_relays)`. The ordinary publication builder
  owns further settings and `start()`. Empty collections reach the ordinary no-delivery-path
  behavior. The crate keeps no relay hints on drafts and no publication state.
- A15. Adding an `h` row is idempotent by group ID and keeps all existing rows, including other
  groups' `h` rows. Any draft and any caller-chosen event kind use the same operation.
- A16. **Handle-owned content-read surface (implemented 2026-11-09).**
  `group.content_subscribe(&Fava, configure) -> SubscribeBuilder` supplies a fresh `h` filter
  for the handle's ID. `configure: impl FnOnce(Filter) -> Filter` sets the caller's content kinds,
  other fields and any limit. The method delegates to an ordinary subscription restricted
  to the handle's relays, adding no limit or subscription lifecycle of its own. The caller
  uses the native builder's settings, callbacks and `start()`.
  Native query composition and handle subscriptions replace the removed `events_in` batch
  workflow. `simple_group_filter(ids)` remains an ordinary filter helper.
- A17. **Per-relay state reads and deferred same-signer versions (updated 2026-12-06).** State
  reads trust events returned by selected relays, with no NIP-11 wait or author restriction
  (2026-11-09 Q2). All three NIP-29 state reads share one uniform lazy per-relay snapshot surface
  on `SimpleGroup`, returning one `(RelayUrl, LatestQuery<T>)` per entry in `group.relays()` in
  the handle's supplied relay order (with no group-wide `metadata` read and no flattened item-set
  `admins`/`members` reads):
  - `group.metadata(&fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMetadata>)>` (kind `39000`,
    `SimpleGroupMetadata::from_event`),
  - `group.admins(&fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupAdmins>)>` (kind `39001`,
    `SimpleGroupAdmins::from_event`),
  - `group.members(&fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMembers>)>` (kind `39002`,
    `SimpleGroupMembers::from_event`).

  Each per-relay query filters by its state kind and `#d: [group.id()]`, restricts both wire
  requests and event admission exclusively to its paired relay via `only_on_relays([relay])`
  (consulting no routers), and tracks the single newest matching event for `(relay, group)` per
  state kind by `(created_at, id)` using `SubscribeBuilder::latest`. Per the user's 2026-12-06
  YAGNI ruling, entries from multiple signing keys on the same relay are never unioned: a newer
  event from any signer on that relay replaces the prior snapshot completely, and deleting the
  current event falls back to the next-newest remaining admitted event or transitions to `None`.

  Every decoded snapshot (`SimpleGroupMetadata`, `SimpleGroupAdmins`, `SimpleGroupMembers`) keeps
  `event_id: EventId` and `relay_pubkey: PublicKey` alongside its decoded NIP-29 state.
  `SimpleGroupAdmins::from_event` and `SimpleGroupMembers::from_event` require matching kind
  (`39001`/`39002`) and a nonempty `d` tag, skip malformed `p` rows, strip empty `""` role cells
  from admin `p` rows while preserving non-empty role order, and return `Some` with an empty list
  when a valid state event carries zero valid `p` rows. Started reads (`LatestSubscription<T>`)
  expose `live() -> Live<Option<T>>` alongside native lifecycle and relay progress (`requests()`,
  `backfill()`, `close()`, `stop()`), letting callers distinguish populated state, present empty
  state (`Some` with empty list), confirmed absent state (`None` at EOSE), relay refusal (`CLOSED`
  with reason), and disconnected/reconnecting state (with retained last-known snapshot) in both
  fresh one-shot (`skip_cache().close_on_eose()`) and ongoing live modes without custom state
  machines in `fava-simple-groups`.

  `simple_groups_admined_by` and `simple_groups_membered_by` take
  `people: impl Values<PublicKey> + Clone`, push `#p` down to each supplied group host via
  `Filter::new().kinds(kind).pubkeys(people)`, and keep `.intersect_by(people, ...)` as the outer
  semijoin so `people` stays bound in the outer discovery context and unrelated `p` entries in
  returned roster events are excluded. The internal
  `pub(crate) metadata_query(&self, fava: &Fava) -> SortedQuery<SimpleGroupMetadata>` remains for
  `SimpleGroupQueries::with_metadata` (`LiveQuery::bind_first`).

  Generic per-relay retention of divergent replaceable events signed by the *same* key across
  different relays remains deferred in `fava-events`
  ([Deferred relay-specific current versions](../notes/relay-specific-current-versions.md)):
  `fava-events` selects a global winner per `(kind, author, d)` by `created_at` then lower event
  ID, and distinct relay signing keys remain distinct coordinates. `fava-simple-groups` adds no
  event history, replacement, deletion, or expiry engine to override `fava-events`.
- A18. Metadata decoding exposes `event_id`, `relay_pubkey`, `id`, `name`, `picture`, `banner`,
  `about`, `private`, `restricted`, `hidden`, `closed`, `livekit`, `supported_kinds`, `parent`,
  and ordered `children`, plus every raw tag. Scalar
  fields use the first readable row; flags are presence; malformed typed rows are skipped.
  The raw tags preserve information for edits. `edit_metadata(Some(&current))` keeps every
  row, replaces `d` with the group's `h`, and changes only fields selected by setters.
  `edit_metadata(None)` begins with `h`. `private(bool)` toggles between `["private"]` and
  `["public"]` (stripping both before appending the chosen marker), and `closed(bool)` toggles
  between `["closed"]` and `["open"]` identically; `restricted`, `hidden`, and `livekit` remain
  presence flags pending live relay verification. The app publishes through the same handle and its
  selected relays; a separate narrower selection is needed only for an intentionally
  narrower operation.
- A19. Management builders exist for kinds 9000, 9001, 9002, 9005, 9007, 9008, 9009, 9010, 9021 and
  9022, each with the group's `h` tag and no author. `put_user` keeps the user's roles,
  `update_pin_list` replaces the whole list, and `edit_metadata` writes a complete metadata edit.
  None refuses empty input.
- A20. Management methods return `EventBuilder`, except the typed metadata-edit draft.
  `SimpleGroupPin` accepts an event ID or coordinate and preserves the complete pin-list order.
  The group publish operation handles their relay selection exactly as for any other draft.
- A21. Open: which further protocol crates to build. `fava-follows`, `fava-nip19` and the
  restored `fava-simple-groups` operations, including live group metadata, are implemented.
  The user has
  named bookmarks, follow sets, mutes, profiles, reactions, articles and long-form, relay lists,
  media servers, NIP-17 direct messages, wikis and drafts as ideas. A list with encrypted items
  goes through `fava-nip51`, which uses the signer's `nip04()` and `nip44()` parts, reading
  either and writing NIP-44 ([fava-nip51](nip51.md), [fava-signer](signer.md) A11–A14).
- A22. A protocol crate needs no registration or startup configuration: using it is calling its
  functions. The user's words on registration concern the first Fava's edit handlers, which fava2
  does not have (2026-08-29: self-registration, then an explicit builder call).
- A23. A protocol crate spells its own kinds and tag layouts (management kinds, the `h` tag,
  kind-10009 rows), so the app writes none of them for what the crate covers. The app still gives
  the kind of what it posts to a group, since no content kind is special there (2026-08-28).
- A24. Malformed rows in a list stay visible in the raw list events, which the app reads through
  its own kind-3 or kind-10009 query; `saved_simple_groups` and `followed_keys` skip them in their
  typed results, and there is no per-row report type (nothing was asked for one beyond the
  2026-08-12 "YES", and the raw event is the diagnostic).
- A25. `fava.follows(authors)` (the `FavaFollows` extension trait in `fava-follows`; it was the free
  function `follows(&Fava, authors)` until the Swift review, [Swift
  bindings](swift-bindings.md) A20, and the examples below keep the older spelling) is the DSL over the nested-query primitive ([fava](fava.md) A31,
  built 2026-11-03, on the user's "fava-follows should just provide a nicer DSL on top of the
  primitive"): `fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(authors))
  .flat_map(followed_keys)`, three lines. It returns a `LiveQuery<PublicKey>`, not a live set, and
  chains no relay settings: put it in a filter field and that filter's subscription runs it under
  its own session and relay settings; `.start()` it to read the set. The fold of the selected
  records to keys is `fava_observations::mapped`, not `fava-follows`' (it kept its own until
  then). An empty author set becomes the existing zero-filter request, so it selects no records and
  holds no route or relay demand; it never builds an `authors: []` filter.
- A26. `fava-nip19` is the pure codec owner specified in [fava-nip19](nip19.md). It depends on
  `fava-primitives` and `bech32` and uses no subscription, publication or runtime owner.
- A28. **A feed of the current account's follows (proposed 2026-11-02, awaiting the user).**
  `follows` takes any live collection of keys:

  ```rust
  pub fn follows(fava: &Fava, authors: impl Values<PublicKey>) -> Live<BTreeSet<PublicKey>>
  ```

  (A25 replaces the return type: `follows` now returns a `LiveQuery<PublicKey>`.)

  `Values` is the input trait of `Filter`'s setters ([fava-observations](observations.md)
  A17), so `follows` takes what `.authors(..)` takes; its own kind-3 read becomes
  `Filter::new().kinds(KIND_CONTACT_LIST).authors(authors)`.

  `Live<Option<PublicKey>>` from `Fava::current_pubkey()` ([fava-scope](scope.md) A28) goes in as it is;
  so do a `Live<BTreeSet<PublicKey>>`, a plain `[alice, bob]` and a `Vec`. No account reads
  as no authors: no filter, no REQ (A25), as the user agreed on 2026-09-06 that no selected account
  means no matching authors. A2 holds: the account reaches the crate as an ordinary live value, and
  the crate has no current-account input of its own. Only A25's signature changes.

  The whole call site, today and proposed:

  ```rust
  // before 2026-11-02: a fixed account, an empty-set branch the app must remember, a wrapper
  let me = fava.default().account().expect("signed in");
  let followed = follows(&scope, Live::fixed(BTreeSet::from([me])));
  let filters = followed.map(|keys| {
      if keys.is_empty() { vec![] }
      else { vec![Filter::new().kind(KIND_TEXT_NOTE).authors(keys.iter().copied())] }
  });
  let feed = Feed::new([scope.subscribe(FilterInput::live(filters))]);

  // proposed: follows an account switch and a new kind 3 from another device
  let followed = follows(&fava, fava.current_pubkey()); // fava-scope A28: no handles
  let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(followed);
  let feed = Feed::new([fava.subscribe(&filter)]);
  filter.kinds([KIND_TEXT_NOTE, 30023]); // later: the feed follows, pages kept
  ```

  `authors(followed)` is the filter-field marker of [fava](fava.md) A32, and
  the feed keeps what it loaded across the change ([fava-feed](feed.md) A20). No
  empty-set branch: an empty set matches nothing ([fava-primitives](primitives.md) A19), so
  `follows` loses its own `if authors.is_empty()` branch too. `Feed::new` keeps its list: a feed is
  a union of subscriptions ([fava-feed](feed.md)). Deleted with this: the REPL's
  `live_author_filters` (`examples/fava-repl/src/collect.rs`, callers in its `account` and
  `subscriptions` modules) and the `account` module's `defaults().map(..)`.

- A29. **Follows made outside the app (2026-11-02, the user's "We should react to outside follows
  too").** `follows` already reacts: its kind-3 read is a held live subscription, and a newer list
  that reaches the event cache replaces the older one, which `fava-observations` delivers as one
  change removing the old id and adding the new event ([fava-observations](observations.md) A15),
  and `follows`' `on_change` applies both (`fava-follows` lib.rs:43–58). No test publishes a newer
  list for the same author (the crate's one live test switches viewers instead); one belongs with
  this.
  What decides whether another app's list arrives is which relays the read asks, which is the
  scope's, as for any read:
  - with the outbox router installed and no exclusive relays, a read by `authors` goes to those
    authors' NIP-65 write relays (`fava-router-outbox` lib.rs:400–415, `Basis::Authors =>
    list.write`), which is where a NIP-65 client publishes Alice's kind 3; an author whose relay
    list is unknown stays unrouted until an indexer is added (lib.rs:42);
  - the scope's `on_relays` are asked as well;
  - with no routers installed, only `on_relays`; with exclusive relays, only those.
  So an outside follow reaches the app when Alice's list is on a relay her scope reads, which with
  outbox routing is the normal case. Nothing new is proposed for it.

  A follow edit built from a stale list can drop a follow made elsewhere. `follow(base, keys)` and
  `unfollow` build on the `base` the app passes and nothing rebases them (A5); if the newer list
  has not reached the cache when the app builds the edit, the published list lacks the outside
  follow. That is the user's own ruling: "construct the event change on top of the best-known
  version at the time of publishing and hope for the best" (quoted under Follows and list edits).
  An app that builds from `followed`'s current list gets the best-known version; nothing checks
  that it did.
- A27. A list concept's crate edits and reads its list through `fava-nip51`: it wraps
  `fava_nip51::List` in its own type, sets its kind and writes its rows as `add_item` and
  `remove_item` calls ([fava-nip51](nip51.md) A11). `fava-follows` is such a crate: `FollowList`
  (A5).
- A30. The 29er Next consumer reads the selected relay's directory through a paged
  `fava-feed` source supplied by `fava-simple-groups`. A directory row's parent comes from
  one nonempty parent tag that does not name the row itself. `fava-simple-groups` owns the
  decoder, and the app decides where to present the row in its tree.
- A31. `fava-simple-groups` provides a fresh edit-time read for account kind-10009 lists.
  An absent list is an empty edit base only after a complete backfill. Public edits preserve
  unknown rows and encrypted content and the draft advances the observed timestamp even within
  the same second. The read and publish are separate operations, so outside changes may still
  win or be replaced as in A29. Local relay browsing is independent of the account write.
- A32. `fava-simple-groups` builds group chat drafts and replies that stay kind 9 and carries
  the parent's event id and author in the group chat convention used by 29er Next. The group
  handle supplies its group id and selected relay. The app supplies message text and user intent.
  The reply convention here does not replace generic Nostr quote handling.

## Design

### What a protocol crate is

A protocol crate knows one protocol: its data formats and what its values mean. It turns that
into codecs, live values, decoders or event builders as the protocol requires. Everything
else belongs to the owners it uses: verification, storage, relays, routing, signing, publishing
and their lifecycles. It checks nothing those owners check, and adds no limit of its own; a query
error or publish error reaches the app unchanged, as the user said of query errors on 2026-08-26.

Its live values are subscriptions it opened through `fava`, mapped to protocol values ([fava-live](live-values.md)). An app can always build any protocol's events
itself.

A crate is drawn around one concept, not around the NIP document that defines its kinds: kind
10009 belongs to simple groups. What every list shares, public and encrypted items and their
edits, is `fava-nip51` ([fava-nip51](nip51.md)), which owns no kind; a list concept's crate wraps
its `List` in a typed list with domain methods (A27).

`fava-follows`, `fava-profile`, `fava-napplets`, `fava-blossom`, `fava-nip19` and `fava-simple-groups` exist. `fava-napplets` supplies read-only NIP-5D manifest decoding and live resolution ([fava-napplets](napplets.md)). `fava-simple-groups` supplies
publishing, management drafts, metadata decoding/editing, saved lists, event/admin/member reads,
relay discovery and live group metadata. `fava-blossom` supplies BUD-03 kind-10063 server lists
and BUD-01/BUD-02 streaming HTTP blob operations ([fava-blossom](blossom.md)). Other protocols are
open (A21). Whether fava2 will have a UI or content-rendering layer above these crates is
unspecified; it is a product question ([Product](product.md)).

### fava-follows

NIP-02 follow sets. The supported vertical is
`follows(&fava, authors) -> LiveQuery<PublicKey>`: the selected kind-3 lists mapped to keys, read
where routing sends them unless the subscription holding it says otherwise, ignoring malformed and
non-`p` rows. It goes into a `Filter`'s `authors`, or `.start()` reads the set (A25, A28).

`followed_keys` is a pure decoder on the ordinary `fava_primitives::Event` and shares its `p`-row
decoder with `follows` (A4). `FollowList` edits a list (A5): `follow` and `unfollow` preserve the
base event's content and tag order, and `finalize(scope.signer())` builds the unsigned event; it
never selects or rebases. `follow_lists`
remains unspecified.

### fava-simple-groups

Construction, publishing, management drafts, metadata decoding/editing, saved lists,
event/admin/member reads, relay discovery and live group metadata are implemented. The generic
relay-specific replacement proposal is deferred; the current event/query owners remain
unchanged (A17).

**Values.** `SimpleGroup::new("id", ["wss://relay1.com/"])?` creates the handle from a nonempty string ID and a
nonempty relay collection, delegating parsing and keeping the input order (A11). A group context
selects fixed hosts for that ID (A9). The exported `KIND_SIMPLE_GROUP_*` constants name the
management kinds, kind 10009 and state kinds 39000–39005.

**Saved groups.** `simple_groups_saved_by(&fava, authors)` returns a `LiveQuery` of `(saver,
group)` pairs from kind-10009 lists. Each readable public row remains its own singleton relay
selection; IDs from unrelated rows are not merged (A7). The `simple_group_list` filter and
`saved_simple_groups` event mapper expose the same composition directly.

**Group content and state.** Reads ask only the selected relays, bypassing routing (A3).

- `group.content_subscribe(&fava, |filter| filter.kinds(9).limit(50))` returns an
  ordinary subscription builder with the handle's ID and relays supplied. The caller chooses
  filter fields and limits (A16). Reactive attributed list/feed composition builds on the native
  query and feed contracts (A30), rather than a batch subscription API.
  Matching events currently intended for a selected relay appear optimistically through the
  shared cache, and confirmed events remain eligible (scope A6).
- `group.metadata(&fava)`, `group.admins(&fava)`, and `group.members(&fava)` each return
  `Vec<(RelayUrl, LatestQuery<T>)>` in the handle's supplied relay order for kinds `39000`
  (`SimpleGroupMetadata`), `39001` (`SimpleGroupAdmins`), and `39002` (`SimpleGroupMembers`)
  (A17). Each query asks and admits only its paired relay without consulting routers or checking
  NIP-11 relay keys, tracks the single newest matching event by `(created_at, id)` without
  unioning multiple signers on one relay, and opens nothing until `.start()`. Every decoded
  snapshot retains `event_id` and `relay_pubkey`; `live() -> Live<Option<T>>` separates a present
  empty state event (`Some` with an empty list) from an absent state event (`None`), while
  `LatestSubscription`'s native `requests()`, `backfill()`, `close()`, and `stop()` surface EOSE,
  `CLOSED` refusals, and connection state in both one-shot (`skip_cache().close_on_eose()`) and
  ongoing live modes. Holding `.live()` or a clone keeps the read open until the last clone drops.
  Per-relay retention of divergent versions signed by the same key across relays remains deferred
  in `fava-events`.
- `simple_groups_on(&fava, relay)` reads typed metadata on one specified relay.

**Publishing to groups.** `SimpleGroupPublish::publish` is the same operation on a single group
and a collection of group references. It takes a draft (`impl EventBuilderExt +
Into<EventBuilder>`), rejecting finalized `Event` and `&Event` at compile time, adds the missing
`h` rows, and returns an ordinary publication builder restricted to their relay union (A13–A15).
To publish an already-signed event to a group's relays, call
`fava.publish(event).only_on_relays(...)` directly.

```rust,ignore
let pizza = SimpleGroup::new("pizza", ["wss://groups.example.com"])?;
pizza.publish(&fava, EventBuilder::new().kind(9).set_content("hello")).start()?;
[&pizza, &pasta].publish(&fava, draft).with_session(other_signer).start()?;
```

**Management.** `put_user`, `remove_user`, `edit_metadata` (with `SimpleGroupMetadataEdit`), `delete_event`,
`create_group`, `delete_group`, `create_invite`, `update_pin_list`, `join_request` and
`leave_request` build the NIP-29 moderation and membership events (A19). Drafts remain editable
until ordinary publication. Metadata edits retain all rows of the selected current metadata,
changing only the fields the app sets. The same handle supplies the edit's publication relays
(A18). Pins are one complete ordered list.

**Saved-group list edits.** `fava_simple_groups::List` is kind 10009 on `fava_nip51::List`:
`add_group`, `remove_group`, `add_relay` and `remove_relay`, each with a private variant for
encrypted rows (`add_private_group` and the rest, [fava-nip51](nip51.md) A6), writing canonical
`["group", id, relay]` rows (one per host, stripping redundant root trailing slashes) and
`["r", relay]` rows ([fava-nip51](nip51.md) A11) and matching existing rows by parsed `RelayUrl`
equality through `fava-nip51`'s predicate helpers.
It implements `EventBuilderExt` and converts into `EventBuilder`. `groups()` and `relays()` read
public rows; `private_groups()` and `private_relays()` return `Option<Vec<...>>` (`None` when
encrypted rows are unknown, per [fava-nip51](nip51.md) A9). Edits retain other rows, content and
order through the primitive and use the supplied best-known list without later rebasing.

**Deferred.** `previous` tags remain skipped. Reference codecs, the LiveKit flow and typed
39003–39005 readers remain separate work.

The requested group REPL remains pending with the implementation ([E2E apps](e2e-apps.md)).
