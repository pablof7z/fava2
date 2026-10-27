# fava-accounts

Who fava2 can act as: the known accounts, the current account, the signer attached to each, and
signing. How a relay's authentication challenge picks an account is in
[Authentication](authentication.md); how a publication waits for its signature is in
[fava-publications](publications.md); how an operation names an account is in [fava-scope](scope.md); how
the `Fava` entry point exposes all of this is in [fava](fava.md).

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
(below).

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

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`.

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way, not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent had dropped
the account app's `log-in` command because it would call `Fava::log_in`, "a second door" beside
`FavaAccounts`, and recommended keeping it dropped. The only thing the agent called a second door is
`Fava::log_in`; the message does not say whether the other account passthroughs on `Fava` go.
See A18 and [fava](fava.md).

### Requested, not met by master

The user decided these; master does not do them.

- Per-capability signer checks: "some kind of ".can_<x>?" will need to be supported" (2026-09-07).
  Firm, but waits on signer encryption, which the user parked: "signer encryption, nip46 support
  are not to be done yet" (2026-09-24). Parked, not unmet. Master has only the snapshot's
  `Account::can_sign()`, whether an attached signer is available now (A16).
- NIP-04/NIP-44 encryption as a reusable primitive, upgrading to NIP-44 on save (2026-08-12, NMP).
  Firm, parked by the same 2026-09-24 words (parked, not unmet). Master has no encryption (A17).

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
the event and finds the signer by its `pubkey`. The design is in [fava-primitives](primitives.md) A3 and A5.

> tests should use fava-signer-local to sign their shit, yes. And introducing a different signing pathway via `Keys` is not good; things should always sign in the intended way via fava.sign(....)

2026-10-25, current conversation; exact session and UTC time unavailable. Tests use
`fava-signer-local` through `FavaAccounts::sign` ([fava-primitives](primitives.md) A14).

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
the earlier signing with the current account by default (A13, A24).

## Assumptions

- A1. An account is a public key. Attaching a signer makes the signer's own public key an account;
  the app does not name the key separately.
- A2. An account can be known with no signer. It is how a read-only account exists: there is no
  separate read-only type.
- A3. fava-accounts keeps nothing across restarts. The app stores what it wants (public keys, which is
  current, how to rebuild each signer) and on start adds each key, selects the current one, and
  attaches the signers again. The app learns of changes through the live accounts level; there is
  no save callback and no payload.
- A4. A signer reports one availability, `Available` or `Unavailable`, when asked. It cannot push a
  change: the app tells fava-accounts to reread it with `refresh_signer_availability`.
- A5. `Signer::sign` is a plain blocking call. Each signing future waits through the existing live
  accounts state, then runs the available signer's call in Tokio's existing blocking pool. The
  future is polled within Tokio. This is an agent implementation choice for current consumers,
  avoiding an OS thread per signature without adding a pool or configuration. Waiting for
  attachment submits no blocking work. State locks are released before invoking the signer;
  unrelated signing can continue. An asynchronous signer trait belongs to the parked signer work.
- A6. One asynchronous `FavaAccounts::sign` operation waits for an attached, available signer and
  returns one signed event or error. `Scoped::sign` delegates to it. The 2026-10-23 ruling settles
  the single-operation choice; the concrete spelling in A21 is the agent API choice. A5's blocking
  signer call remains.
- A7. Signing work is in memory and retained by its future. Dropping that future releases unfinished
  work; a blocking signer call already running may finish, with its abandoned result discarded.
  A persisted publication asks again after restart. No timeout is added.
- A8. fava-accounts selects the signer of the named account (A24), waits for availability and
  passes the fixed event to it. `Signer::sign(&Event)` returns the `Signature` over `event.id`;
  fava-accounts attaches it to a copy of the same event. The event keeps its author, fields and id;
  fava-accounts neither rebuilds it nor calculates the id again. It does not compare a returned
  event, verify the id, or verify the signature; neither does the next owner.
- A9. Removing an account also drops its signer and, if it was current, leaves no account current.
  Logging out is removing. Clearing the current account without removing it is a separate call.
- A10. Selecting an unknown account is refused; selecting the already current account changes
  nothing. Adding a known account again changes nothing. `add_signer` adds or reattaches; there is
  no separate replace call (one way of doing a thing).
- A11. Every change produces a new revision of one complete snapshot: accounts in public-key order,
  the current key, and each account's signer availability. Signers themselves are never in it.
- A12. Error kinds: `AccountError::{UnknownAccount}`, which implements `Display` and
  `std::error::Error` like `SignError`; `SignError::{NoAccount, Signer}`. An unknown account or
  unavailable signer leaves signing waiting instead of producing an error. `SignerError` carries the
  signer's message.
- A13. Replaced by A24. The 2026-10-25 rule signed as `event.pubkey`; before it, signing had a
  current-account fallback.
- A14. An operation names its account by public key, in `Scope::account` (the user's 2026-07-28
  "internally it should be a pubkey" backs the key over any bech32 form). On 2026-09-17 08:07 the
  user said the scope's account "should be a signer or a session"; at 08:36 the user asked for minimal
  changes and not to change anything because the user used a wrong name like "Signer" or "Account", which
  keeps the key ([fava-scope](scope.md) A1).
- A15. Names say "account" (`FavaAccounts`, `Account`, current account). The 2026-10-14 choice to keep
  "account" settles the earlier account/session question: there is no session rename.
- A16. There is no signer capability beyond signing. Open, and waiting on the parked signer work:
  the user asked for per-capability checks such as encryption (".can_<x>?", 2026-09-07). The
  snapshot's `Account::can_sign()` answers only whether an attached signer is available now.
  Recommendation: keep the availability check; add capability checks with signer encryption.
- A17. `LocalSigner`, a key held in memory, is the only signer fava2 ships; it is always available.
  Remote (NIP-46) and encrypting signers are parked (2026-09-24).
- A18. `Fava` has no account passthroughs. `Fava::accounts()` is the one account door; signing is
  on a scoped/default operation handle ([fava](fava.md) A6, A7). The user's "remove the seocnd door, fine" (2026-09-24) named
  `Fava::log_in`; the other eleven forwards went by the one-way rule. Logging in is `add_signer`
  then `select_account`.
- A20. An event still waiting for its signer carries an absent signature:
  `fava_primitives::Event.sig: Option<Signature>` holds `None` before signing
  ([fava-publications](publications.md) A4). The user wished for something other than an all-zero
  value — `null`, `""` or `"signature-pending"` (2026-08-12) — and later called the
  pre-signature value an event with "an empty sig field" (2026-09-15); neither quote specifies
  this exact representation. fava-publications holds the absent value and emits it on the shared sink
  the same as any other record, through the installed fava-events input callback
  ([fava-publications](publications.md) A8); [fava-subscriptions](subscriptions.md) shows it too. fava-accounts
  only produces the real signature.
- A21. **Concrete single-operation contract (2026-10-25; account parameter A24).** The one method is
  `FavaAccounts::sign(account: Option<PublicKey>, event: Event) -> impl Future<Output =
  Result<Event, SignError>> + Send + 'static` with `Event` from
  [fava-primitives](primitives.md). `Scoped::sign(event)` forwards to it.
  `Signer::sign(&self, event: &Event) -> Result<Signature, SignerError>`. There is no
  `SigningInput`, no `UnsignedEvent` and no builder input; the earlier 2026-10-23 contract had them.
  It is an agent API choice following the user's 2026-10-25 ruling.
- A22. **Fixed publication boundary (2026-10-25).** A publication holds an `Event` whose `sig` is
  `None` and passes it, unchanged, to `FavaAccounts::sign`. Its author, fields and id remain
  fixed: `publish(Event { pubkey: alice, id: alice_id, sig: None })` under a Bob account scope
  stays Alice's event. The handoff preserves the event without a mismatch check or new publication
  rejection. The account that signs it is the scope's (A24), whichever key authored the event.
- A23. **Private key API.** `LocalSigner::from_private_key_bytes([u8; 32])` takes decoded private
  key bytes and `private_key_bytes()` returns them. Text conversion belongs at the application
  input and display edges: key text is hex, while `nsec` and `npub` name Bech32 encodings.
- A24. **Signing account (2026-10-27).** The account that signs is an argument of
  `FavaAccounts::sign`, supplied by the scope ([fava-scope](scope.md)), never derived from the
  event or the current account. `None` returns `SignError::NoAccount` from fava-accounts, the one
  place it is decided. A named account waits for its attached, available signer as A4 describes.
  The `Signer` contract is that it signs only events whose `pubkey` equals its own `public_key()`;
  `LocalSigner::sign` compares them and returns a `SignerError` whose message reports a pubkey
  mismatch. fava-accounts does not repeat the comparison, and neither does any caller. The signer
  signs the supplied `event.id` without validating or recomputing it. The error text is an agent
  choice.

## Design

### The accounts owner

`fava-accounts` has one owner, `FavaAccounts`, of every known account, the current account, and the
signer attached to each (A1). An `Account` is a public key with its signer's last reported
availability, `None` when no signer is attached (A2). Several accounts are known at once, and at
most one is current.

fava-accounts is live process state only (A3). `FavaAccounts::snapshot()` returns the complete
`Arc<AccountsSnapshot>`: its `revision()`, `current()` and `accounts()`, plus `account(key)` to
find one (A11). `FavaAccounts::live()` returns a `Live<AccountsSnapshot>` whose change signal means
"reread" ([fava-live](live-values.md)). `current_account()` reads the same snapshot, and
`Account::can_sign()` on a snapshot's account answers whether its signer is available now.

The transitions are:

- `add_account(key)`: know an account without a signer.
- `add_signer(signer)`: attach a signer, adding its account if unknown; returns the key.
- `select_account(key)`: make a known account current.
- `clear_current_account()`: leave no account current.
- `remove_account(key)`: forget the account and its signer; clears the current account if it was
  this one (A9).
- `refresh_signer_availability(key)`: reread the signer's availability (A4).

Known-account rules and errors are in A10 and A12. An app restores its accounts at start with these
same calls; fava2 stores nothing and chooses no storage (A3).

### Signers

A signer implements `Signer`: `public_key()`, `availability()` returning
`SignerAvailability::{Available, Unavailable}`, and `sign(&Event)` returning the `Signature` over
`event.id` or a `SignerError` (A5, A8). A signer refuses an event authored by another key (A24).
The signer is the app's; fava-accounts attaches it and never exposes it.

Each kind of signer is its own crate. `fava-signer-local` provides `LocalSigner`, which owns an
in-memory private key: `generate()`, `from_private_key_bytes` and BIP-340 signing (A17, A23).
No encrypting or remote signer exists yet; both are parked (A16, A17).

### Signing

Signing goes through fava-accounts only (A6):

```rust
pub fn sign(&self, account: Option<PublicKey>, event: Event)
    -> impl Future<Output = Result<Event, SignError>> + Send + 'static;
```

The signer is the named account's; `None` is `SignError::NoAccount`, and neither `event.pubkey`
nor the current account substitutes (A24). The event's author, fields and id pass through
unchanged (A8, A21). Missing attachment or availability leaves a named account waiting. Account-state
changes reconsider waiting work; an available signer's blocking call runs away from the caller's
thread (A4, A5). The returned signature is attached to the fixed event, and the future resolves
once. Future retention and cancellation are A7; error kinds are A12.

[fava-publications](publications.md) retains its unsigned event and awaits this same operation
with it (A20, A22). Its persistence and delivery remain publication concerns.

### Which account acts

An operation names its account only through `Fava::scoped` with `Scope::account`
([fava-scope](scope.md), A14); naming none leaves it empty, and what follows is each operation's own
rule — signing's is A24 above (the scope's account only), publication's fixed event is A22, and a
read's or an AUTH challenge's are [Authentication](authentication.md)'s. A scoped account never
changes which account is current. The account signs and answers relay authentication; a read has no
account of its own. Publishing does not gate on whether a signer is attached or available: an
unsigned event admits either way, and `fava-publications` awaits `FavaAccounts::sign`
with it until the signer answers ([fava-publications](publications.md) A6).

Values that depend on the current account follow it by mapping `FavaAccounts::live()` into a live
input, for example the current account as a live author set for
[`fava-follows`](protocols.md). When no account is current the set is empty, and a filter whose
live author set is empty matches nothing ([fava-subscriptions](subscriptions.md)).

### From `Fava`

`Fava::accounts()` returns the `FavaAccounts` owner. A scoped/default handle signs through
`FavaAccounts::sign` with its scope's account and an event, returning the signing future (A21,
A24).
`Fava` forwards no other account call (A18).
