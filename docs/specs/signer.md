# fava-signer

What fava2 signs and encrypts with: the `Signer` trait, its NIP-04 and NIP-44 encryption, and
their errors, nothing else. How a scope carries the
signer is in [fava-scope](scope.md); how a publication signs and what it does when its author's
signer is missing is in [fava-publications](publications.md); how the `Fava` entry point holds the
default signer is in [fava](fava.md); how a relay's authentication challenge gets a signer is in
[Authentication](authentication.md).

## Requested

Messages typed in the NMP and first Fava repositories are included where they direct how accounts
and signers behave; fava2 replaced those codebases and serves the same product.

> literally all events, nip29 or not, have the same problem; obviously nmp should allows for the creation and signing without having to specify pubkey, created_at; …
> the app should just say "use the active signer" or "use this explicit signer" (for when it wants to publish with a signer that is not the currently logged in one) …

2026-07-28 15:47, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. About NMP.
*Adjacent* (publications): an event is signed by the active signer unless the app names another.

> … about identity: it should default to using the identity active with an optional signer; whether it's on the call to creating the event builder or a .with().. I don't have a strong preference one way or the other; whatever is more ergonomic.

2026-07-28 16:08, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. About NMP.

> … 2. B. But .explicit shouldn't be an npub... npub (any bech32) is outward-facing decoration; internally it should be a pubkey. Nothing internal should use bech32 encoding, …

2026-07-28 20:16, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, answering an agent's
question on the type of an explicitly named signer. An account is named by its public key.

> … * existing events can be encrypted using nip04 or nip44 -- I believe both are supported; we should default to supporting both and upgrading any event we find into nip44 (i.e. if we find an old event that has nip04 encryption, when the user .save()s it it uses nip44 encryption).
> * encrypting event payloads is, on its own, a recurring primitive that goes beyond "lists" and should be a reusable primitive (i.e. nip-60 and nip-61 also uses it outside the context of lists). …

2026-08-12 09:35, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. About NMP lists.
*Adjacent* (protocols): encryption is signer work. The user parked signer encryption on 2026-09-24
and asked for it on 2026-11-02 (below).

> … this is incorrect; we already put sig: "0000000..." while the remote signer responds; I'm very confident this is something you told me you had already done somewhere else (although I wish the sig wasn't a bunhc of 0000 but rather either null or "" or something like that or even explicitly "signature-pending")

2026-08-12 10:17, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`, answering an agent's claim
that an operation whose signer is offline cannot show an unsigned event in a live query.
*Adjacent* (publications): an event waiting for its signer is visible with a placeholder
signature. The wish for `null`, `""` or `"signature-pending"` is an idea, not settled.

> … 9. group.joinRequest() needs to receive the current user's pubkey? that sounds dumb, it should be whatever signer is passed in, defaulting to active signer: …
> 11. kind of an addendum, but perhaps it would be better if EventBuilder allowed receiving a signer, … What I'm thinking is, that we currently (I think) if we are offline and we attempt to publish an event and we are using a nip46 signer, we need to distribute the unsigned event (we don't have a signature from the remote signer until we go online, but if I say "hello" in a chat, while offline, it should show up on anything that has an nmp.observe() that matches it. But, obviously, it must carry the right pubkey, even though I don't have a signature yet. …

2026-08-12 11:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, reviewing an agent's
native-app guides for NMP.

> … 5. local is a bad name, even a remote signer has a locally-persisted footprint (the connection string or whatever we used to authenticate with the remote signer). what you're describing sounds like a private key. Checkpoint is a terrible name too. It sounds like the key will change into something else in the future.
>    Let's brainstorm more on this point; I don't think we nailed it yet, let's hone in on what it would look like in iOS and in Android, for storing anything that is sensitive material (i.e. a remote signer's local private key is also some sensitive material we would treat the same). NMP shouldn't overstep on how to store it (i.e. shouldn't require storing a private key in some very secure storage that might require biometrics or shit like that; it should be up to the developer to choose, we can provide some primitives, but we need to be careful not to overstep the bounds of what NMP should do and what it's not its responsibility).
> …
> 10. ok. The NIP46 support is WIP, but we want to architect considering that signatures are async and can take actual real time.

2026-08-12 11:37, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, answering the agent's
`NMPLocalAccountCheckpoint` (item 5) and its answer on signers (item 10).

> 5. how about NMP access a session.restore() and a session.save() -- apps provide some kind of callback or interface or soemthing that NMP calls when there's a change in session payload (i.e. a new signer is added, or a signer is removed (i.e. logged out), or the active pubkey changes), and the app calls session.restore() with the payload, and the app is in charge of saving/restoring the payload in whatever storage it wants. NMPEngine(config) could also include the config.sessions which the app calls directly with the sessions payload to restore.
>    nmp-store (or whatever is the name of the database) could provide some sugar on top that persist the unencrypted payloads in the nmp.redb database itself in case users want to use that for example.
>    What would that look like? …

2026-08-12 15:00, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. Changed on 2026-09-06
(below): no persistence interface and no database-backed account storage.

- An agent listed five design choices, the fifth being that with app-provided session persistence,
  signer and session changes take effect only after `save(payload)` succeeds, and that without
  persistence sessions are in memory; the user answered "5. YES" (2026-08-12 16:00, Codex session
  `019ff067-4650-7720-9526-4a9bb2c3e9b7`). Changed on 2026-09-06 with the rest of the
  persistence interface.

Before the next message the user asked whether an unreachable NIP-46 signer would make every other
signer fail to restore (08:53), and twice what a "temporary signer" is (08:54, 08:57).

> all this runtime-attached business sounds completely made up, like all those cases, even if they were true and there was some hardware thing that the app needs to re-expose, then that's literally the same as a nip46 signer that is not currently reachable; the account is still known, it's part of the restored sessions, it's just the signer is currently "down" or whatever, but this "runtime-attached" is ltierally stupid and made up. …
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

2026-08-13 09:10, Codex session `019ffa34-cdfe-7171-a6c2-6ad978d61833`, answering an agent's
"runtime-only signer" design for NMP.

> 1. don't follow the `engine.sessions.add` too blindly, I don't know if that's the normal way swift code is structured, use your judgement, I don't know rust/kotlin/swift and I'm not familiar with its best practices
>
> about NMPPublicKey vs NMPReadOnlyAccount, but doens't the signer object need to provide stuff like .sign(), .encrypt() and stuff like that? or that's not needed and signers sign in some other way? I don't know, I come from OOP so maybe this is wrong in this setting.

2026-08-13 09:21, Codex session `019ffa34-cdfe-7171-a6c2-6ad978d61833`. The sketch above is
illustrative, by the user's own words.

> … it's not, no removeSigner, just remove() …

2026-08-13 09:27, Codex session `019ffa34-cdfe-7171-a6c2-6ad978d61833`, answering an agent that
proposed a distinct operation for removing a signer while keeping the public key.

> ok, and this will still work with the approach where the app does something like NIO02.following(author: $currentPubkey) so that if the current account switches the list will automatically change, right?

2026-08-13 09:52, Codex session `019ffa33-a831-78c3-8d4f-f49ae73ddbfd`.
*Adjacent* (protocols, subscriptions): values built on the current account follow a switch.

> … if editing an event that has encrypted content and the app says "add this encrypted tag to it" and the signer has no encryption support fucking obviously we can reject immediately, if the app says "add this tag unecrypted" we dont fucking need to read whats in the content; we just add the fucking tag and that's it …

2026-08-13 16:16, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`, rejecting an agent's claim
that publishing refuses when it cannot construct the event immediately. Two minutes earlier the user had
asked whether a "missing cryptographic capability" meant a signer without encryption support.
*Adjacent* (publications): an operation needing a signer capability the signer lacks is refused at
once.

> … this part sounds wrong to me; I don't know why it would do that tbh

2026-08-15 14:19, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`, about an agent's
finding that changing the active pubkey in NMP reran every open observation.

> yeah, file as an issue, we should still keep things correct even if they have no bad side effects, so that unwanted recompute should be fixed at some point

2026-08-15 14:21, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.
*Adjacent* (subscriptions): switching the account recomputes only what depends on it.

> the app also needs to fucking know if the event is failing to be signed (i.e. a remote signer is not reachable) so that's also something we need to know …

2026-08-17 15:38, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.
*Adjacent* (publications): whether signing is stuck is observable.

> publish(event, relays?, signer?) ?

2026-08-17 21:16, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. An idea; the account
is later named through `with_account`, then `scoped` (below).

> dude, seriously, please stop say "zero app callers" -- yes, of course there are zero app callers of things we are fucking designing right now! apps DO need to say "sign with this fucking signer"!!!! jesus christ!
>
> capabilities (if by that you mean nip29, nip02) shouldn't be determining the author themselves, that's not DRY, nor SRP, it should be the underlying mechanism (event builder I guess?) that does that; not redoing the same fucking code in a million places. like on swift it could be nmp.follow(bob, as: alice) or nmp.follow(bob) (follow with the current account) …

2026-08-17 21:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.
*Adjacent* (protocols, publications): one mechanism decides the author; protocol crates do not.

> … current account, if we can pass an optional signer on the Demand that would make sense too to have as an option …

2026-08-17 21:56, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`, answering which
identity NMP uses when a relay challenges a read.
*Adjacent* (authentication): the current account is the default identity for reads too.

> … 2. publishes an event using a remote signer that's not reachable => but the user still is able to see the event (although the app can mark that it hasn't been signed yet nor published anywhere)
> …
> the unpublished event is seen as unpublished, the signer is contacted and a signature received, publishing to the known relays (app relay, p-tagged pubkeys' relays we have their relays for, the user's own relays, etc) begins. …

2026-08-18 20:47, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, a scenario the user wrote
to capture offline publishing. *Adjacent* (publications).

> "a signer has it" is meaningless, we sent it for signature and we're going to receive a signature back, or not -- there is no "the signer has it and it will answer next week", the signer is usually stateless …

2026-08-18 21:04, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> … let's ensure that, just because today's it's not implemented in this way (SPECIALLY because its not implemented this way!) that the spec does gather that we want signing to go through one door instead of being something that each part has to figure out. …

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`, answering an agent's note
that NIP-29 operations must resolve the author through the same path as plain publishing.

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, …

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.
*Adjacent* (product): the one-way rule, applied here to signing.

> use a reactive $current pubkey in your example

2026-08-24 14:54, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> … 2. let write = fava.by(my_public_key).publish(edit)?; => the `.by(my_public_key)` is OBVIOUSLY completely unnecessary, right???? …

2026-08-25 15:48, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Publishing as the current
account needs no account argument.

> so invite could perfectly not include it and it would be picked up like any normal event builder when it publishes, right? I'm pretty sure it doesn't belong there

2026-08-29 18:30, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, after asking why the
NIP-29 `invite()` required an `author`.

> of course eventbuilder shouldn't pin any fucking author on new() -- it should work exactly like on ReplaceableEventEdit -- there's literally zero reason for it to behave differently -- is there?

2026-08-29 18:33, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`.

- An agent asked how an authorless builder is finalized; the user chose "Only publish finalizes
  it (Recommended)", where publishing supplies the author (2026-08-29 18:37, Claude Code session
  `d65dca15-449d-4cab-9ad6-91d637f1120a`). *Adjacent* (publications).

> None of they should pin the author; at least I don’t think either should do that. Is there a reason they are pinning the author explicitly?

2026-08-29 23:54, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, about the NIP-02 and
bookmark builders. The account comes from the operation, not from a builder.

> Let’s do one for everything account related

2026-08-30 07:37, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`, answering an agent's proposal
of a NIP-02 REPL as the next end-to-end app. *Adjacent* (e2e-apps).

> That’s way too big of a surface for a single e2e app.
>
> It should just be account and stuff immediately related to it like publishing publishes with the right account, queries get automatically recompiled when the account switches if it’s using a $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`, answering a plan that also
covered profiles, contacts, NIP-05 and bookmarks. *Adjacent* (e2e-apps).

- An agent proposed narrowing the account app to account lifecycle, writes using the selected
  account, `$currentPubkey` queries that follow a switch, and results of the old account not
  affecting the new one; the user answered "Yes" (2026-08-30 11:52, Pi session
  `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`).

> about with_relay_access => shouldn't that just be, default to querying from the context of the current account (if there is one), and simply overridable with something like .as(some-other-pubkey) -- equivalent to .by(\<pubkey).publish(some-eventbuilder) ? …

2026-08-30 16:02, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> how about we do .with_account(\<pubkey>) for both publishing and querying instead of .authenticated_as and .by()? or it creates implementation problems to use the same name for publishing and querying?

2026-08-30 16:07, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> yes => .with_account()
>
> the publish as x on a connection owned by y could just be let evt = EventBuilder::new().by(x); fava.with_account(x).publish(evt) -- right?

2026-08-30 16:11, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`, answering whether to
fold `.with_account()` in and drop `.by()` and `.authenticated_as()`.

> … no Query::with_relay_access at all; that was the whole point of fava.with_account, right? …

2026-08-30 18:12, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> 1. even if the app had no signers, we would still need to run the authentication policy of the app; maybe the app allows the user to sign in at that point....
> 2. yeah, I guess the simpler solution would be that each connection to a relay is associated with the logged in account? that would certainly be the easiest? if the app is unauthed, the moment the app logs in all unauthed connections "belong" to that pubkey?

2026-08-31 10:32, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.
*Adjacent* (authentication): logging in can happen in answer to a relay's challenge; point 2 is
floated as an idea.

> … About author, yes, with_account and yeah, the removing author being required from event builder is wanted.
>
> If I remember correctly we had an idea of allowing an app to say “publish this as bob, send it through Alice’s authed relay connection” though that kind of stuff is very very narrow and can be delayed if it’s hard to do

2026-08-31 21:26, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The second paragraph
is an idea that may be delayed.

> 1. let the app auth policy determine what pubkey is used to authenticate …

2026-09-01 15:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, answering which
account authenticates a socket shared by Alice's query and Bob's publish.
*Adjacent* (authentication).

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

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. `with_account` is
changed to `scoped` on 2026-09-17 (below); the rule that no account means the current one stands.
This changes the earlier ways of naming the signer on the builder or the call: on the event builder
or a `.with()` (2026-07-28 16:08), `EventBuilder` receiving a signer (2026-08-12 11:08),
`nmp.follow(bob, as: alice)` (2026-08-17 21:24) and `EventBuilder::new().by(x)` (2026-08-30 16:11).

> add a part about signers
>
> there can be different types of signers, each in their own crate, signers can take time to answer or they might be temporarily unavailable

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> … the event becomes immediately visible (as unsigned if the signer is not yet available because we're offline) in observers that have filters matching the new event. …

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (publications).

> … The MVP should be able to satisfy the requirements of ~/Work/mosaico project
> …
> * multiple keys signing events …

2026-09-03 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. It was one item of the Mosaico
MVP, which the user removed on 2026-09-06 ([Product](product.md)); it is no requirement by itself.
Several known accounts rest on the user's switching between them (2026-08-13, 2026-09-07).

> … i.e. if a publish fails because of X that should be of no concern to publish() [this is just ONE example of MANY], … but when eventX becomes publishable to relay1 then things proceed automatically (i.e. eventX gains a signature because the signer that was offline comes in and accepts signing it, or relay1 comes online, or we go online, or relay1 accepts our authentication, etc, etc)
> …
> Again, this is just ONE example, but in prior attemtps publish() had gained knowledge of "is the relay autheenticated?" "do we need authentication from the relay?" "is the relay connected", "is the signer present?" etc etc etc …

2026-09-04 11:32, Codex session `01a06c15-d2ba-7101-8760-294407e415b6` (goal objective).
*Adjacent* (product, publications): whether a signer is present is the accounts owner's fact;
publishing proceeds when the signer comes back without knowing why it waited.

> … To be clear, a NIP-46 signer should EXCLUSIVELY use exactly the same public consumers to say "I need to subscribe on relay x to filter y" and shit like that; it shouldn't be some constumized thing; just use exactly the same shit all external apps would use.
> …
> this sounds like it's coupling a specific reactive value (account) inside a subscription -- how is that not just another reactive value like the result of a subscription? i.e. how is current_account() being reactive not exactly the same "I can change" value as \<kinds:[3], authors:[1]> --> both can change, both need its consumer to be able to react to it? …

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`, answering an agent's review
that a subscription using the current account must observe fava-accounts.
*Adjacent* (live-values, subscriptions).

> no, that's stupid, a signing request is ephemeral,. it either succeeds almost immediately or it doesnt mean anything

2026-09-04 21:30, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, answering an agent's design in
which fava-publications persisted a signing request id for a new signing owner to reattach after
restart.

> storing account/session stuff in redb is retarded -- let's remove that -- how complex is the interface to save/load accounts? shouldn't fava-accounts-* just not exist and apps provide whatever save/load interface they want? should be really really simple, no?

2026-09-06 14:15, Pi session `01a0770e-b399-77cf-b8bc-16f98cb29cad`, after asking what fava2's
database-backed account crate did; an agent had explained that it stored each account's public key
and opaque app-defined session bytes. This changes the 2026-08-12 session save/restore interface
and the database sugar.

- An agent reported that Quartz keeps account persistence in the app, that Applesauce and Welshman
  leave storage to apps, and that only NDK owns it, and proposed removing that crate;
  the user answered "do it" (2026-09-06 18:12, Pi session
  `01a0770e-b399-77cf-b8bc-16f98cb29cad`), and "apply it" to the change that removed it together
  with every session-payload API (18:24, same session).

> … I want the minimal boilerplate possible for an app to be able to do stuff like the following (pseudocode!)
>
> fava.subscribe(Query({ kinds:[9999], authors:[ fava_nip02::followed_by([ fava.session.current_account() ])])
> …
> fava.with_account(\<some-logged-in-pubkey>).publish(eventbuilder)
> …
> fava.with_account(\<my pubkey>).sign(eventBuilder) …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> .snapshot() vs .live() is pretty clear

2026-09-06 21:23, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, answering an agent that found
`current()` and `selected()` too close and proposed `watch_current()`.

- An agent proposed `fava.accounts().current().snapshot()` to read once and `.live()` to follow
  changes, with the rule that no selected account means no matching authors, never an
  unrestricted query; the user answered "ok, I guess that's good" (2026-09-06 21:24, Pi session
  `01a07702-4d7e-749b-8a2d-d4933d976e56`).

> … some relays requiring authentication, queries might be reactive, there are different accounts that the app can switch from. Etc. …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, listing what a normal app
needs from fava.

> … 5. I don't like the term "account". Keys are NOT accounts, and that's a philosophical stance. I imagine it more like `fava.sessions.login(Fava::Signer::PrivateKey.new('nsec1.....'))` or `fava.sessions.login(Fava::Signer.ReadOnly.new('npub1....'))`
>
> 6. I like `let alice = fava.withSession('<alice>'); alice.sign(....) or alice.publish(....)` -- I think that's a very nice DSL. …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, on the first API exploration.

> … 5-6. Ok, converging too, mark it down. I'd say that all signers can have parts that are unavailable; for example some signers can't do nip44 encryption/decryption so some kind of ".can_\<x>?" will need to be supported. …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. It answers an agent that
proposed "sessions, not accounts": `fava.sessions().login(...)`, a read-only input that is not a
signer, and `with_session` binding actions without changing the selected session. On 2026-09-17
the user asked not to rename things because of the user's own naming (below).

> and this DSL still allows for the reactive queries pattern, right?
>
> let sub = fava.subscribe(fava.query().kinds([1], authors: [ nip02::follows_of(fava.currentPubkey()), nip02::follows_of('someotherpubkey') ])

2026-09-07 09:48, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.
*Adjacent* (subscriptions, protocols).

> "should publishing through a read-only session fail immediately" => yes, agreed. …

2026-09-07 10:22, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, answering an open question in
the agent's API exploration.

> … 1. "S[Digning-job phases belong inside Publications; retain intent, signed event and meaningful outcome" => I would say this belongs in a new fava-sign small simple crate that all it does is receive "a signature for this event is needed" and it signals when the signature is ready or rejected …

2026-09-10 08:35, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`, annotating an agent's
redesign of publishing. Changed below, the same morning.

> … fava.scoped({ with_account: 'bobsPubkey' }).publish() …

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent* (scope).

- A critique the user relayed held that `fava-sign` need not be a new crate because fava-accounts
  already signs; the agent then proposed putting waiting for a signature in fava-accounts, as one
  wait-and-sign operation returning an observable handle used by fava-publications and relay
  authentication, with no `fava-sign` crate, and asked to update the design; the user answered
  "update the spec" (2026-09-10 09:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`).
  This changes the 08:35 `fava-sign` crate.

> unsigned publications need to be included (i.e. I should be able to publish something while offline and see it as an unsigned event because my signer is not available right now) …

2026-09-10 20:28, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.
*Adjacent* (publications, subscriptions).

> … Account to be used (in case relays are/might need AUTH, or for publishing …

2026-09-11 14:10, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, listing what
`fava.scoped(…)` sets. *Adjacent* (scope).

> … No req_as. The use of the account is just in case a relay demands auth so we may auth with that account …

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. A read has no account
of its own; the account signs and answers AUTH.

> … 2 yes, if a relay issues some authentication requirement because of a req the auth policy is enacted (with the account on the scope as the one the auth policy receives) …

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.
*Adjacent* (authentication, scope).

> no, nothing special should be in FavaHandle methods! it should all just fucking call fava.subscribe() -- ideally FavaHandle::subscribe doesn't even exist and fava.scoped({ use_relays: false }) produces some thingy that carries that whatever is called next (ie.. fava.scoped.....{subscribe,publish,sign,...} executes with whatever options were choosen in the scoped() call.
> …
> fava-events doesn't have "pending rows" -- it just has no rows. the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field …
> …
> whatever fucking shorthands you invented to add to this shit is just syntax sugar on top but fava.only(['relay1']).account(bob) should be just equivalent to fava.scoped({ only: ['relay1'], account: bob })

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`, answering an agent that
proposed a pending-publication value that is not an `Event` and asked about an `only` shorthand.
*Adjacent* (events, publications, scope): signing through a scope carries the scope's account like
any other operation; an event waiting for its signer is an ordinary event with an empty signature
field, which narrows the 2026-08-12 wish for `null`, `""` or `"signature-pending"`; an account
shorthand would only be sugar for `scoped`.

> ok, for now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc.... we might add the syntax sugar later …

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. This changes the
2026-09-03 `fava.with_account(bob)`: an operation names its account only through `scoped`.

Superseded for identity on 2026-11-02: "I am pushing back on the "only scoped()" for identity and
all that, so don't keep resurfacing it..." ([fava-scope](scope.md#who-acts-and-how-relays-are-used)).
Identity has its own door; the ruling still holds for relays.

> … Scope::account shouldn't be `Current`, I don't know what that `Current` class is but it's wrong, it should be a signer or a session

2026-09-17 08:07, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> let's focus on minimal changes, don't change anything just because I use the wrong name like "Signer" or "Account" -- stay focused on the minimal possible change we can ship related to this scoped() thing -- I want to land things, not eternally expand the scope of things

2026-09-17 08:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`, answering an agent that
recommended letting a `Session` govern both signing and NIP-42 authentication. This changes the
08:07 "it should be a signer or a session": the scope's account stays an account key, as in
[fava-scope](scope.md) A1.

> … fava.scoped({ account: bob, sources: { relays: [relay1] } }.publish(...) -> publish as bob in relay1
> …
> fava.scoped({ account: bob }.publish(...) -> publish as bob in whatever the router say to publish to …

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. *Adjacent* (scope).

> * signer encryption, nip46 support are not to be done yet …

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. Changed for
encryption on 2026-11-02 (below); NIP-46 support stays not to be done.

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way, not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent had dropped
the account app's `log-in` command because it would call `Fava::log_in`, "a second door" beside
`FavaAccounts`, and recommended keeping it dropped. The only thing the agent called a second door is
`Fava::log_in`; the message does not say whether the other account passthroughs on `Fava` go.
This was about `FavaAccounts`, since removed (2026-10-28, below).

### Requested, not met by master

The user decided these; master does not do them.

- NIP-04 and NIP-44 encryption and decryption in signers (2026-11-02, which unparks the 2026-09-24
  "not to be done yet"), and the per-capability check: "some kind of ".can_<x>?" will need to be
  supported" (2026-09-07). Designed in A11–A14; master has neither. Searched
  `git grep -n -i -E 'nip-?04|nip-?44|encrypt|decrypt' master -- crates examples`: every hit is
  `fava-nip49` or a caller of it.
- Upgrading a list to NIP-44 on save (2026-08-12, NMP) is the lists' work
  ([Protocols](protocols.md)); the signer gives it the operations.

> err on the side of deleting checks; these checks are too stupid and trying to protect across boundaries they dont own...
>
> … whoever calculates the event id thats it, we don't need to recalculate to check it, nor manipulate tags or shit, or if a signature is requested from a signer fava-publisher or whatever shouldnt be doing a bucnh of extra checks...
>
> … fava-publisher or whatever is called should just say "I need a signature from signer bob for this payload" and whenever the signature comes back it carries on with whatever is next

2026-10-01 08:47, Codex session `01a0f28b-b64c-79b0-99bd-da5d5317a8bd`.
The builder constructs the payload; fava-accounts selects and waits for its signer. fava-publications
continues from the signature without re-checking other owners' work. This does not select a new
signer return type or settle verification of external input.

> no, our own signer's signature shouldn't be checked! you keep trying to add WAY more pre-emptive checks across boundaries that needed! you should ALWAYS default to LESS checks, err on the side of NOT checking things rather than on pre-emptive checking/validating things.

2026-10-10 09:31 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. Sharpens the 2026-10-01
entry above specifically against our own signer's own produced signature: it is not to be checked
by anything downstream of the signer (see [fava-events](events.md) and [fava-publications](publications.md)
for where such a check would otherwise sit).

> 1. keep "account"
> 2. return the signature string, exclusively. Signers return signtures. that's it.

2026-10-14. The user selected these choices verbatim.

> it doesn't need to compare anything! that's not the role of accounts! doesnt need to verify the returned body, verify id nor signature! simply get the fucking signature and put it in the fucking event.

2026-10-14T09:29:59.200Z, Pad `c-720f36`. This corrects the return-event checks in fava-accounts.

### Type rename

An agent proposed renaming five owner types the way `Events` became `FavaEvents`, among them
`Accounts` → `FavaAccounts`. The user agreed:

> fix them via subagents

2026-10-21, current Codex conversation; exact session and time unavailable. The Rust type
`fava_accounts::Accounts` is now `fava_accounts::FavaAccounts`. This renames the type only;
behavior is unchanged.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

### One asynchronous signing operation

> Yes, one async signing operation; we might revisit this in the future but for now a single async signing. Same approach: update the relevant crates README with the proposals per $write-readme and do the same subagent re-review as for point 2.

2026-10-23, current Codex conversation; exact UTC time and session identifier unavailable.
The user confirms one asynchronous signing operation, replacing A6's remaining interface question.
The request authorizes target README proposals and independent review before implementation.

### Signing takes an event

> signing should be an explicit .sign() action imo and event builder shouldn't be involved imo; it should be fava.sign(raw_event) and use the raw_event.pubkey to get the fava signer

2026-10-25, current conversation; exact session and UTC time unavailable. This changes the
2026-10-23 builder input to signing (`SigningInput::Builder`, removed by A21): signing takes
the event and finds the signer by its `pubkey`. The design is in [fava-primitives](primitives.md) A3 and A5; the 2026-10-28 ruling below
settles who signs.

> tests should use fava-signer-local to sign their shit, yes. And introducing a different signing pathway via `Keys` is not good; things should always sign in the intended way via fava.sign(....)

2026-10-25, current conversation; exact session and UTC time unavailable. Tests use
`fava-signer-local` through the signer ([fava-primitives](primitives.md) A14).

> public key is ALWAYS hex
> secret key is ALWAYS hex (and should be called "private key", not "secret")
>
> nsec => bech32 private key
> npub => bech32 public key

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.

### Signing names its account

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-27, current conversation; exact session and UTC time unavailable. The plan was an agent's,
and the user directed that it be implemented. Its signing section: `FavaAccounts::sign` takes an
`Option<PublicKey>` account and the event; `None` returns `SignError::NoAccount`, handled once in
fava-accounts; a named account waits for its available signer as before; selection never falls back
to `event.pubkey` or the current account; `Scoped::sign(event)` keeps its signature and forwards the
scope's account; unsigned publication signing forwards the record's scope account; the `Signer`
contract requires matching public keys, `LocalSigner` compares them, and neither the REPL nor
fava-accounts repeats the check; signing uses the supplied event ID without validating or
recomputing it. This changes the 2026-10-25 "use the raw_event.pubkey to get the fava signer" and
the earlier signing with the current account by default. The 2026-10-28 ruling below changes this
again: the signer is told to the scope, so no account is looked up.

### Signers belong to scopes

An agent reviewed `fava-accounts` (the pubkey-to-signer registry, the separate current account,
pull-based availability and an untimed wait for a signer). The user judged:

> I would say most of those responsibilities are YAGNI; I'm not sure if there's a point of having a "fava-accounts" concept at all

> a signer can be created (could be a local (always available) signer, or a remote (might not be available right now) signer), regardless, the signer object is always available, even if actual operations from the signer are not immediately available

> fava can be told "use this signer by default"

> scopes are told "use this signer", so there's no "lookup" and "waits if that signer is missing or unavailable" only makes sense for when a signer is a remote signer that can't sign, but the remote signer CAN receive a .sign() order, but it can't fulfill it until the remote signer comes online, but that's something the remote signer should own anyway

> we would expect publications that have a signer need on a signer that is not available to just sit there with a "signer for x unavailable" type of error or something

> Don't we always know the public key that we want to publish something with?

> I do care about republications of other people's events.

2026-10-28, current conversation; exact session and UTC time unavailable. These change the
registry design the earlier entries produced: the known accounts, the current account, the
signer attachment, `refresh_signer_availability` and the untimed wait for an attached, available
signer (2026-08-12 to 2026-10-27) are gone; "account" stays only as the public key a signer signs as
(the 2026-10-14 choice to keep the word stands). The "signer for x unavailable" error is
`SignError::SignerUnavailable`. The last two answer how a restored publication finds its signer
(its event's author, which an unsigned event always has) and why a publication keeps its connection
account apart from the author.

### Signer construction and direct signing input

The user asked, in this order:

> can we do LocalSigner::from(nip19::decode(<nsec>)) so that it also works with LocalSigner::from(nip49::decrypt(<ncryptsec>, <password>)) ?

> should we make accounts.sign be able to take a non-finalized event builder so that it calls finalize internally?

> what if we also make the signer itself accept a fava-event-builder

2026-10-28, Codex session `01a181ef-db13-7233-8deb-49cbf0a40588`; exact earlier UTC times
unavailable. "accounts" is the registry that has since been deleted; the question now applies to
`Scoped::sign` and the signer. Specified in A2, A8 and A10.

### Direct signing may derive a fresh event

An agent explained that converting an existing event through `EventBuilder::from(&event)`
clears its `pubkey`, `created_at`, `id` and `sig`, then finalization fills the unset fields again.
The user permitted that behavior for the proposed direct signing operation:

> that's fine signer.sign(event) can wipe those fields

2026-10-28 12:14, Codex session `01a181ef-db13-7233-8deb-49cbf0a40588`. This permits direct
`signer.sign(event)` to derive a fresh event instead of preserving the original author, time,
id and signature. It does not change `EventBuilder::finalize`'s rule that explicitly set draft
fields are kept ([fava-event-builder](event-builder.md) A17). Specified in A10.

### Signer encryption

> we need to add nip04/nip44 encryption/decryption support to signers

2026-11-02 08:36, Claude Code session `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`. This changes the
2026-09-24 "signer encryption … not to be done yet"; NIP-46 support stays not to be done. The
2026-09-07 ".can_<x>?" and the 2026-08-13 refusal at once now apply. Specified in A11–A14.

### The NIP and the peer move here

On 2026-11-06 (Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`) the user moved
decryption out of lists ("it shouldn't be up to high level order components like List to own
decrypting their underlying payload") and asked for `fava.decrypt` and `fava.encrypt`; the
orchestrating session's outline, which he approved with "ok, go ahead", put NIP-04 versus NIP-44
detection and the peer rule in this crate, with `fava` only delegating. The full words are in
[fava-nip51](nip51.md#requested). This amends A14; A15 is new.

## Assumptions

- A1. A signer is a public key and an asynchronous signature over a finalized event (the backend
  `signature`, A2); the public `sign(draft)` built on it returns the signed event (A10). It may
  also have NIP-04 and NIP-44 encryption (A11). The signer object always exists, whether its
  operations can be fulfilled right now or not.
- A2. `Signer::signature(&Event)` is the backend primitive. It returns a
  `SignerFuture<Signature>`; `SignerFuture<T>` is a boxed `Send + 'static` future of
  `Result<T, SignerError>`, the same shape as `fava-relay`'s `BoxFuture`, and every asynchronous
  signer operation returns one (it replaces the signature-only `SignFuture`). An unreachable
  remote signer leaves its future pending and shows its own reachability; `Err` is a final
  refusal. fava2 adds no availability poll and no timeout. Dropping the future abandons the
  request. An agent API choice following the 2026-10-28 words.
- A3. A signer signs only events whose `pubkey` equals its own `public_key()`;
  `LocalSigner::signature` compares them and returns a `SignerError` whose message reports a pubkey
  mismatch. Nothing else compares. The error text is an agent choice.
- A4. `fava-signer` holds only `Signer` (with its provided `sign`, A10, and `decrypt`, A14),
  `Encryption` (A11), `peer` (A14), the signer's `Encryptor` (A15), `SignerFuture`, `SignerError`,
  `SignError` and `EncryptionError`, and depends on `fava-primitives` and `fava-event-builder`. There is no
  registry, no current signer, no availability and no persistence. The app holds its signers and
  its own list of accounts; it restores them on each start and passes them to `Fava::new`
  ([fava](fava.md)).
- A5. `SignError` is `NoSigner` (the scope or publication has no signer), `SignerUnavailable(pubkey)`
  (the author's signer was not provided to this process) or `Signer(SignerError)` (the signer
  refused) or `Build(BuildError)` (the draft has no kind). All implement `Display` and
  `std::error::Error`.
- A6. The signature is attached to the event as the signer returned it. Nothing verifies the event
  id or the signature, and our own signer's signature is not checked by anything downstream (the
  2026-10-01, 2026-10-10 and 2026-10-14 rulings above).
- A7. `Scoped::sign` and unsigned publication ask a signer directly; the choice of signer is
  [fava-scope](scope.md)'s and [fava-publications](publications.md)'s. The signer is never looked
  up by key at signing time, except that a restored publication matches the signers given to
  `Fava::new` by its event's author ([fava-publications](publications.md)).
- A8. `LocalSigner`, a key held in memory, is the only signer fava2 ships; its futures are ready
  at once. It has both encryptions (A13). Remote (NIP-46) signers are parked (2026-09-24).
  `LocalSigner` converts with `TryFrom<[u8; 32]>` (the one raw-key
  validation; the output of `fava_nip49::decrypt`) and `TryFrom<Nip19>` (an `Nsec` delegates to it,
  any other entity is an error), so `LocalSigner::try_from(fava_nip19::decode(nsec)?)?` and
  `LocalSigner::try_from(fava_nip49::decrypt(ncryptsec, password)?)?` work with `?`. The error is
  `fava_signer_local::Error`, a `std::error::Error`. There is no `from_nsec` shortcut and no
  `from_private_key_bytes`. `private_key_bytes()` returns the bytes. `fava-signer-local` depends on
  `fava-nip19`, not on a runtime.
- A9. An event waiting for its signer carries an absent signature (`fava_primitives::Event.sig:
  Option<Signature>` is `None`; [fava-publications](publications.md) A4). The user's wish for
  `null`, `""` or `"signature-pending"` (2026-08-12) and "an empty sig field" (2026-09-15) do not
  specify the exact representation.
- A10. `Signer::sign(draft: impl Into<EventBuilder>)` is a provided method returning the signed
  `Event`: it finalizes the draft as `public_key()`, asks `signature`, and attaches the result. An
  `Event` or `&Event` converts through the one `EventBuilder` conversion from an event (author,
  creation time, id and signature cleared; kind, tags and content kept, as permitted above); an
  `EventBuilder`'s explicit fields follow `finalize`. A draft without a kind fails with
  `SignError::Build`. `sign` is skipped by the vtable (`where Self: Sized`) and
  `impl Signer for Arc<S: ?Sized>` forwards the two required methods, so `Arc<dyn Signer>` and
  `LocalSigner` share one operation with one import. `Scoped::sign` delegates to it. Work on an
  event whose id and author must stay fixed, such as a retained publication
  ([fava-publications](publications.md)), calls `signature`. Agent design, reviewed by Opus.
- A11. **Encryption is a part of the signer.** `Signer::nip04()` and `Signer::nip44()` return
  `Option<&dyn Encryption>`: the signer's NIP-04 or NIP-44 (version 2) encryption, or `None` when
  it has none. Both are provided methods returning `None`, so a signer without encryption writes
  nothing, and `impl Signer for Arc<S>` forwards them. `Encryption` has
  `encrypt(peer: PublicKey, plaintext: &str) -> SignerFuture<String>` and
  `decrypt(peer: PublicKey, ciphertext: &str) -> SignerFuture<String>`: the peer is the other
  party (the signer's own public key for content only its owner reads), the text is the NIP's own
  payload text. These are the operations NIP-07, NIP-46 and NIP-55 signers expose, so a remote or
  extension signer forwards them as they are. A remote signer leaves the future pending while
  unreachable, as with `signature` (A2); `Err` is a final refusal, including a ciphertext that
  does not decrypt. The names follow the NIPs' own `nip04`/`nip44` vocabulary. Agent design.
- A12. **The capability check is the part.** `signer.nip44().is_some()` is the user's
  ".can_<x>?"; there is no separate `can_*` method, so the check and the operation cannot
  disagree. An operation that needs a part the signer lacks gets `None` synchronously and refuses
  at once, before building or publishing anything (2026-08-13); the refusal and its error type are
  that operation's own. Signing is not a part: every signer signs, and a scope without a signer is
  read-only (A7). The capability is the signer's fixed fact; it is not a live value. A remote
  signer that turns out to refuse a part answers `Err` from the operation. Agent reading of
  "some kind of ".can_<x>?""; the user confirmed it and the names: "ok go with Option, names are
  fine" (2026-11-02).
- A13. **`LocalSigner` encrypts with its key.** `LocalSigner` returns `Some` for both parts; each
  future is ready at once. It holds a private NIP-04 part and a private NIP-44 part, each sharing
  its `Arc<Keypair>`, and `nip04()`/`nip44()` return references to them. Both NIPs use the
  unhashed x coordinate of the ECDH shared point (`secp256k1::ecdh::shared_secret_point`, not the
  SHA-256-hashed `SharedSecret`). NIP-04 is AES-256-CBC with PKCS#7 padding and a random 16-byte
  IV, text `base64(ciphertext)?iv=base64(iv)`. NIP-44 is version 2 exactly as the
  NIP specifies: conversation key by HKDF-SHA256 extract with salt `nip44-v2`, a random 32-byte
  nonce, HKDF expand (info the nonce, 76 bytes) into the ChaCha20 key and nonce and the HMAC-SHA256
  key, the NIP's padding, the MAC over nonce and ciphertext, base64 payload. Nonces
  and IVs come from the operating system's entropy, as in [fava-nip49](nip49.md) A4. The cipher
  code is private to `fava-signer-local`: both NIPs need the private key's ECDH, so only a signer
  holding the key can run them, and `LocalSigner` is the only such signer. This differs from
  `fava-nip49`, which works on a key before any signer exists. The NIP-44 length bounds on
  plaintext (1 to 65535 bytes) are the protocol's and fail with a `SignerError`, as does a text
  that cannot be decoded or does not decrypt under either NIP; nothing else is checked. No conversation key is cached. Tests use the NIP-44 official vectors, kept as `src/vectors/nip44.vectors.json` (from <https://github.com/paulmillr/nip44>), and a NIP-04 ciphertext made with `openssl`. The protocol
  sources are <https://github.com/nostr-protocol/nips/blob/master/04.md> and
  <https://github.com/nostr-protocol/nips/blob/master/44.md>.
- A14. **Which NIP, and with whom (amended 2026-11-06, the user's outline).** The parts
  (`Encryption`) encrypt and decrypt the text they are given. The crate also decides, once for
  every caller, what `fava.decrypt` and a draft's `encrypt` need: `Signer::decrypt(peer,
  ciphertext)` is a provided method (`where Self: Sized`, like `sign`) that reads a text with
  `?iv=` (NIP-04's separator; NIP-44's base64 never has `?`) with the NIP-04 part and any other
  with the NIP-44 part, refusing at once with `EncryptionError::NoEncryption` when the signer lacks
  that part. Writing is always NIP-44 (A15). `fava_signer::peer(&event, reader)` is the other
  party of an event's encrypted content: the author when someone else wrote it; when the reader
  wrote it, the reader itself for a replaceable or addressable kind (a list or setting kept for
  its owner, whose public `p` rows name other people), else the first `p` tag naming a key (a
  message the reader sent), else the reader. The user's rule was "the author; the `p` tag when I'm
  the author"; the kind ranges are the agent's refinement after review: on its own the rule would
  decrypt my own mute list, whose public items are `p` tags, with the first muted key. Before this
  the caller decided both ([fava-nip51](nip51.md) read either NIP itself); `fava` now only
  delegates ([fava](fava.md) A50).
- A15. **Drafts encrypt with a signer; `EncryptionError`.** `impl Encryptor for dyn Signer`
  ([fava-event-builder](event-builder.md) A26) encrypts with the NIP-44 part from
  `public_key()`, to `peer` or to its own key, and returns that key with the ciphertext; a signer
  without NIP-44 is refused at once. `EncryptionError` is `NoSigner` (no signer to encrypt or
  decrypt with; `fava`'s logged-out or read-only session), `NoEncryption` (the part is missing)
  and `Signer(SignerError)` (refused, or does not decrypt), with `From<SignerError>`. It is the
  error of `Signer::decrypt`, the signer's `Encryptor` and `fava.encrypt`/`fava.decrypt`. Agent
  design, reviewed by Opus.

## Design

### The signer

A signer implements `Signer`: `public_key()` and `signature(&Event) -> SignerFuture<Signature>`,
the signature over `event.id` or a `SignerError` (A1, A2, A3). A remote signer owns its waiting:
the order can be given before it can be fulfilled, and the future stays pending until it can (A2).
Each kind of signer is its own crate. `fava-signer-local` provides `LocalSigner`: `generate()`,
the `TryFrom` conversions, BIP-340 signing and both encryptions (A8, A13).

```rust
pub type SignerFuture<T> =
    Pin<Box<dyn Future<Output = Result<T, SignerError>> + Send + 'static>>;

pub trait Signer: Send + Sync + 'static {
    fn public_key(&self) -> PublicKey;
    fn signature(&self, event: &Event) -> SignerFuture<Signature>;
    fn nip04(&self) -> Option<&dyn Encryption> { None }
    fn nip44(&self) -> Option<&dyn Encryption> { None }
    fn sign(&self, draft: impl Into<EventBuilder>)
        -> impl Future<Output = Result<Event, SignError>> + Send + 'static
    where
        Self: Sized; // provided (A10)
}

pub trait Encryption: Send + Sync {
    fn encrypt(&self, peer: PublicKey, plaintext: &str) -> SignerFuture<String>;
    fn decrypt(&self, peer: PublicKey, ciphertext: &str) -> SignerFuture<String>;
}

impl<S: Signer + ?Sized> Signer for Arc<S> { /* forwards public_key, signature, nip04, nip44 */ }
```

### Encryption

A signer's NIP-04 and NIP-44 encryption are parts it has or lacks (A11). Asking for the part is
the capability check, and a missing part refuses at once (A12):

```rust
let nip44 = signer.nip44().ok_or(EditError::NoNip44)?; // refused before anything is built
let content = nip44.encrypt(signer.public_key(), &private_items).await?;
let items = nip44.decrypt(signer.public_key(), &event.content).await?;
```

`EditError::NoNip44` stands for the calling operation's own error. `LocalSigner` has both parts
and computes them with its key; the cipher code is private to `fava-signer-local` (A13).

Most callers use the crate's choices instead of a part (A14, A15):

```rust
let peer = fava_signer::peer(&event, signer.public_key()); // the author, or the p tag I sent to
let plaintext = signer.decrypt(peer, &event.content).await?; // NIP-04 or NIP-44, by the text
let draft = draft.encrypt(&signer).await?; // Arc<dyn Signer>: NIP-44, authored by the signer
```

### Who signs

The signer is data on the operation, never looked up. `Scope::with_session(..)` tells a scope which
session to use, a signer or a read-only key ([fava-scope](scope.md) A28, built 2026-11-02);
`Fava::log_in(..)` tells fava which one to use by default, and `Fava::current_pubkey()` is live, so
values that depend on the logged-in key follow a switch ([fava](fava.md)). A scope's session is its
signer's public key, or a bare read-only key, and is who reads and publishes run as
([Authentication](authentication.md) A12).

`Scoped::sign(draft)` is `Signer::sign` on the scope's signer (A10), or fails with
`SignError::NoSigner` when the scope has none (no account, or only a bare key). [fava-publications](publications.md) signs an
unsigned event with the signer whose key is its author: the scope's signer when it is published,
the signer given to `Fava::new` after a restart, and `SignError::SignerUnavailable(pubkey)` when
there is none. A scope without a signer is read-only: no account, or a bare key.
