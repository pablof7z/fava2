# Authentication

NIP-42: how fava answers a relay that asks a connection to authenticate, who decides, and as
whom. Connections, REQs and sends are in [fava-relay and fava-relay-pools](relays.md); signers and signing in
[fava-signer](signer.md); the scope that names an account in [fava-scope](scope.md); what a publication
records per relay in [fava-publications](publications.md); rules that hold everywhere, such as signals
instead of polling, in [Product](product.md).

## Requested

Most of these words were typed in sessions of `~/Work/nmp` and `~/Work/fava`, the libraries fava2
replaced; the user treats the three as one product. Names in those quotes (`nmp`, `fava-auth`,
`observe`, `RelaySessionKey`, `Nip42Publisher`, `with_account`, `fava-wire`) belong to that older
code. What each quote means for fava2 today is said after it.

> … like say for example we want to add to nmpui:
> …
> * relay status [connected, authed, reconnecting, whatever]
> …
> should we have these primitives/components in nmpui?

2026-07-13 06:26, Codex session `019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`. In `~/Work/nmp`. Idea, not
settled: an app-facing relay status that includes being authenticated. It bears on the open
question in A18.

> … this "app policy" how does that actually work? can the app support showing the user a questions "hey, do you want to authenticate to relay x?" and hand down that decision back to nmp with whatever the user said on a per-case basis?

2026-08-11 11:30, Codex session `019ff095-8e04-7251-bde4-7198d79c2426`. In `~/Work/nmp`, after pasting an agent's explanation of its publish flow (agent text, not quoted): when a relay answers
`auth-required:`, the app's policy either allows AUTH, denies it (that relay's delivery ends), or
gives no answer (the delivery stays parked).

> … 10. ok. The NIP46 support is WIP, but we want to architect considering that signatures are async and can take actual real time.

2026-08-12 11:37, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. *Adjacent* (accounts): the signer that signs an AUTH event may take real time to answer.

> perhaps "exception" is not a good word? because, for example, I could imagine an app automatically nip-42 authing into a relay that I have in my 10009 or 10050 instead of asking me to AUTH

2026-08-12 20:48, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. An agent had proposed turning the user's own declared relays (kinds 10009, 10050) into
exceptions to a local-network block. Idea, not settled here: auto-AUTH to the user's own relays
without asking. It returns as a policy fava could ship on 2026-09-03 10:08 and 2026-09-07 08:34.

> that's completely the wrong injection point -- nip42 should be (and I'm pretty sure already is) something the app gets called by when a relay says "I need you to auth" -- not something that a write intent says

2026-08-17 21:45, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> regardless "AccessContext::Public" or "public" it's compeltely stupid concept anyway; it's either auth or not auth... "public" is retarded

2026-08-17 21:45, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> that concept should just not exist in nmp at all

2026-08-17 21:46, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The same point for fava2: a connection is unauthenticated or authenticated; there is no
"public" access. See the change of direction under 2026-08-24 21:23 and the 2026-09-01 15:05 quote.

- An agent quoted its own finding "NIP-42 visibility is connection-scoped"; the user agreed
  ("yeaht that makes sense", 2026-08-17 21:48, Claude Code session
  `1a41c8d1-2303-4932-9eb3-76e98c9f111d`).

> although when we're publishing we already know the pubkey we're publishing as so asking the code to also send us the pubkey through some other means it's kind of dumb

2026-08-17 21:49, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. A publish authenticates as the account it publishes as.

> >When a relay challenges a read, which identity does NMP
>
> current account, if we can pass an optional signer on the Demand that would make sense too to have as an option
>
> not sure what to do with the second thing, I leave that one up to you

2026-08-17 21:56, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The first line is the agent's question, which the user quoted. Who authenticates a read was
later changed: by default the current account, overridable per call (2026-08-30 16:02); then the
app's policy decides (2026-09-01 15:39); then the scope's account is the one the policy receives
(2026-09-11 18:11).

> … REQ-ID-009: if the relay asks for auth to publish, the app's logic of how to handle should be ran; if the app decides we dont auth then that publishing responsibility is terminated with the auth failure. …

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Ruling on an agent's candidate requirement, in a list of rulings.

- An agent asked for approval of `RELAY-ID-1`: neutral relay identities `RelayAccess::Public` and
  `RelayAccess::Authenticated(alice)`, so public and Alice-authenticated use of one URL stay
  distinct. The user agreed ("2. yeah, I think that makes sense", 2026-08-24 21:23, Pi session
  `01a03010-045c-7aeb-b3c1-9c0876893281`). The distinct identities still hold (2026-09-18 10:14
  below); the name "public" was rejected again on 2026-09-01 15:05.
- In the same exchange an agent proposed `QUERY-ACCESS-1`: a query keeps how it accesses a relay,
  and results from a public connection and an Alice-authenticated connection are never merged. The
  user said "QUERY-ACCESS-1 sounds good a priori" and then "QUERY-ACCESS-1 approved" (2026-08-24
  21:30 and 21:31, same session). This was changed on 2026-09-11 15:42: events read over AUTH as
  one account are visible to every account's scopes.

> what I'm saying is that nip42 support is not just for fucking publishing

2026-08-30 15:08, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. An agent had recommended a crate named `fava-publisher-nip42` beside the publishers; the user
first asked "why would it be fava-publisher-nip42 and not fava-nip42?" (15:08, same session).
AUTH serves reads and writes alike.

> … there aren't any other authentication mechanisms against a relay -- why split fava-auth and fava-auth-nip42?

2026-08-30 15:25, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Answering an agent's proposal of a contract crate and a NIP-42 implementation crate.

> about with_relay_access => shouldn't that just be, default to querying from the context of the current account (if there is one), and simply overridable with something like .as(some-other-pubkey) -- equivalent to .by(\<pubkey).publish(some-eventbuilder) ?
>
> the execution of a policy at the query level is kinda weird; that means we'd have a separate policy for the publishing path -- I think the policy should be something at the fava engine level and the app decides when to say yes

2026-08-30 16:02, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Answering an agent's API that set relay access and a policy on each query. One policy, at the
engine level, for reads and writes. The first paragraph changes the 2026-08-17 21:56 answer and
is itself changed on 2026-09-01 15:39.

> how about we do .with_account(\<pubkey>) for both publishing and querying instead of .authenticated_as and .by()? or it creates implementation problems to use the same name for publishing and querying?

2026-08-30 16:07, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Adjacent* (scope): one way to name the acting account, for reads and writes. In fava2 that is
the scope's account ([fava-scope](scope.md)).

> yes => .with_account()
>
> the publish as x on a connection owned by y could just be let evt = EventBuilder::new().by(x); fava.with_account(x).publish(evt) -- right?

2026-08-30 16:11, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. An agent asked whether to fold `.with_account()` into the design and drop `.by()` and
`.authenticated_as()`; the user agreed.

- An agent asked whether the authentication owner should watch for challenges itself, holding its
  own lease per authenticated relay session and watching the shared inbound stream, or be invoked
  by whoever saw a challenge; the user picked the option "Passive watcher (Recommended)"
  (2026-08-30 17:58, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`). This is changed
  on 2026-09-01 14:58: the authenticator connects to no relay.

> where does "AuthenticationOutcome" live? I don't think enum for authentiation should be defined anywhere in fava_query, and for sure there shouldn't be two enums for the same thing

2026-08-30 18:06, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> … yes, on not carrying two sources of truth for one fact.
>
> …
>
> no Query::with_relay_access at all; that was the whole point of fava.with_account, right? …

2026-08-30 18:12, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Answering an agent's list of fixes, among them keeping one source of truth for a fact and
dropping a per-query relay-access setter.

- In the same answer the user agreed to another of those fixes ("yes on storying RelayAccess
  instead of author", 2026-08-30 18:12, same session): a write keeps the relay access it
  authenticates under, rather than an account field beside its author, so a write parked across a
  restart still authenticates as the account chosen for it. It followed the user's demand that a
  write under `with_account` reach an authenticated connection ("RouteRequest::access() still
  hardcodes RelayAccess::Public => must be fixed", 2026-08-30 16:15, same session). *Adjacent*
  (publications). A12 authenticates a send as its event's author instead.

> No, an app needs to be able to show the user a dialog and let the user answer and once the user answers something happens.
>
> For example if a user tries to send a message and it needs to be published and when we connect we see the relay says the user needs to auth before they can publish no auth should happen until the user ajswers and the moment the user answers it auths and publishes. (Obviously all as effects/signals, not by imperatively coupling everything together) …

2026-08-30 18:34, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. An agent had shown a policy written as a closure and as a trait implementation, both deciding
from a list of approved relays; the user asked whether they were two ways of doing the same thing
(18:19, same session), then wrote this.

- An agent proposed folding a `Defer` decision, a signal for pending authentication demands, and
  holding the waiting publication into the design; the user agreed ("Yes, fold it in.",
  2026-08-30 19:38, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`).

> I mean of course we should always be listening for auth challenges and applying the auth policy the app wants for it -- I mean, yeah, obviously

2026-08-31 10:29, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. An agent had counted the cost of watching unauthenticated connections for challenges.

> 1. even if the app had no signers, we would still need to run the authentication policy of the app; maybe the app allows the user to sign in at that point....
> 2. yeah, I guess the simpler solution would be that each connection to a relay is associated with the logged in account? that would certainly be the easiest? if the app is unauthed, the moment the app logs in all unauthed connections "belong" to that pubkey?

2026-08-31 10:32, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Item 2 is an idea; it is changed by the 2026-09-01 15:50 quote, where a connection is matched by
who it is authenticated as.

> this is all too complicated and a bit bikeshedding -- can't we delay the "bob has active subscriptions but it was unauthed on r1.com, alice had to auth on that same websocket so now bob is authed as alice on the connection to r1.com"? it's such an obscure bug that I would prefer not to stall on this, capture it as something to revisit in the future, but, pragmatically, this is so unimportant it shouldn't delay anything

2026-08-31 10:39, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> I just literally don't understand why observe has to know fucking anything about auth? why is it in passing things around for some authentication? I don't get it -- /hash-out /high-level

2026-08-31 11:49, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. An agent had described unmerged work in which the query side asked the authentication owner
how far authentication had got. The user sent the same words again at 12:05.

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

2026-08-31 12:36, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. The "yes" answers an agent's eleven-bullet restatement of
what the user wanted from authentication, which the user had asked for at 12:22. The user agreed
that: (1) fava handles the proof itself, once per connection, so reading and writing both benefit;
(2) proving identity is a disclosure, so it never happens automatically, and the app decides per
relay every time; (3) the app can hand the decision to the person, and nothing is signed until
they answer; (4) it works when nobody is signed in, the app offering a sign-in and the new account
answering; (5) a message being sent does not fail while the prompt is open, and goes out once the
person approves; (6) after approval the query that got nothing resumes and delivers; (7) the app
can see which relays are currently asking and answer any of them; (8) the app can tell apart not
asked yet, declined, rejected by the relay, and accepted but still refused; (9) one account being
refused does not disturb another account's reading or writing on the same relay; (10) one way says
"do this as this account" for reading and publishing; (11) reconnecting, switching accounts and
relays that ask endlessly are handled without leaking identity or spinning. Point 2 is changed on
2026-09-03 10:08 (fava should ship policies that authenticate automatically); point 8 is changed on
2026-09-01 14:39 ("just rejected with a different reason"). The numbered steps in the quote are
directional, as its last line says; step 3 is narrowed on 2026-09-01 22:07.

> why call it "generation" then if it means connection? why use such obscure meaningless words?
>
> and yes, obviously when a new connection comes in the authentication is told and that's it... fucking obviously, and obviously anything should be able to know "the connection to this relay was reseted" as a first class citizen... aren't these things like fucking mega obvious???

2026-08-31 18:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had asked how the authentication owner learns of a new connection, using the word
"generation" for which connection. *Adjacent* (relays): a reset connection is visible to anything
that cares.

> … “The rename”? You mean not using meaningless words like “generation” yes I want that done
>
> …
>
> About author, yes, with_account and yeah, the removing author being required from event builder is wanted.
>
> …
>
> If I remember correctly we had an idea of allowing an app to say “publish this as bob, send it through Alice’s authed relay connection” though that kind of stuff is very very narrow and can be delayed if it’s hard to do

2026-08-31 21:26, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's list of pending items. The last paragraph is an idea, deferred.

> Why not per relay?????!

2026-09-01 06:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent said the authentication wake-up signal was one for all relays; it then agreed a
per-relay signal is better and asked whether to do it, and the user answered with a proposal
command whose argument was "fucking of course" (06:13, same session).

> The retry must NOT complete until there is a finality on the decision; so the publish on that relay shouldn’t advance unti there’s either a reject or an accept. There’s no giving up because there’s no retry because there’s no decision.
>
> About rendering the prompt; that’s what the auth policy should do, isn’t it?
>
> Fava….auth_policy( some callback the app registers that gets called when a decision is made) isn’t that what we had decided?

2026-09-01 13:24, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Answering an agent's walkthrough in which a publish refused with `auth-required:` waited on a
prompt and no retry would fire after the user answered.

> Authentication denied is not a valid state of relay delivery outcome (which could just be called PublishingResult); authenticationdenied is about authentication status, not publishing …

2026-09-01 13:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Adjacent* (publications): a publication's per-relay outcome carries no authentication state.

> 1. auth-required = Rejected when the app policy says not to auth to the relay …

2026-09-01 14:24, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had asked whether an `auth-required:` answer makes that relay's delivery `Rejected`,
noting that rejected is final.

> 2. OH my fucking god!!! this should be SIGNALS! the connection moved from a state where the authentication was requested to a point where the authentication is either rejected by the policy or accepted by the policy, when it's accepted by the policy changes into authenticating and it either fails or succeeds, if it succeeds the connection is now authenticated as alice; the publishing resumes because the connection moved on to the state it wanted; if the connection had moved to state authentication rejected (by the policy) or authentication failed (by the relay) then the publishing goes into failed because authentication was requested to publish and the authentication didn't happen
>
> basically the publisher receives ok, failed, auth-required and goes into "I need to see a change in this connection's authentication state" and carries on from there.
>
> this is not so hard; it's a state machine with signals. …

2026-09-01 14:30, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had asked what wakes a publication destination parked on authentication.

> that's just rejected with a different reason

2026-09-01 14:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had proposed a separate outcome, `AcceptedButStillRefused`, for a relay that accepts
the AUTH and still answers `restricted:`. This changes the 2026-08-31 12:36 agreement that the app
tells "accepted but still refused" apart from a rejection.

> why is all this garbage so stupidly complicated!!! this is all insanely yagni!!!
>
> the authenticator shouldnt connect to any fucking relay!!!
>
> are you fucking insane?!??!?!?!

2026-09-01 14:58, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had explained that the authentication owner opened its own connection to each relay,
with its own timeouts, polling to learn when to let go (the user had asked at 14:57 "why would the
authenticator open a connection to a relay??!?!?!?!!??!?!"). This changes the 2026-08-30 17:58
answer to an agent's question, in which the user picked the option "Passive watcher
(Recommended)": an authentication owner holding its own lease per authenticated relay session.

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
> Oh, no, alice has REQs under the relay on state Unuathenticated but now the relay is on state Authenticated(bob) -- this is such a corner case I really don't care which way it solves, I sersiouly don't either just ignore it or fucking close alice's REQs because her relay went away (relay1.com:Unauthenticated no longer exists; it's as good as relay1.com:Disconnected from the perspective of that fucking subscription; alice's active REQs on relay1.com are saying "I need to execute on relay1.com:Connected < x < relay1.com:Authenticated(alice)" -- but seriously -- this is sooooooo rare that I don't care and this shit shouldn't hold any of this garbage implementation back -- this all needs to be simplified or I will lose my fucking mind

2026-09-01 15:05, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The unauthenticated state is named "Unauthenticated". AUTH goes into the existing connection.
What waited carries on because the connection's state changed, without the authentication code
knowing what waited.

> yes, because even thogh I said like a million times that all this shit should just be state machines and signals you keep ignoring me and building stupid fucking garbage coupled everywhere

2026-09-01 15:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent reported that a review proposed a connection state enum matching the user's state
machine.

> 1. let the app auth policy determine what pubkey is used to authenticate …

2026-09-01 15:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had asked which account authenticates one connection that carries Alice's query and
Bob's queued publish when the relay sends AUTH. This changes the 2026-08-30 16:02 default (the
current account).

> if socket 1 is authenticated as alice, and the current account is bob -> fava.publish(bobsBuilder) would not find a relay1:unauthenticated nor a relay1:authenticated(bob), so from it's perspective there is no relay1 connection active -- it would, very roughly probably end up triggering a "I want a relay for relay1:unauthenticated" and the pool or whatever wouldn't find a relay1:connecting or anything with a state below relay1:authenticated(bob)
>
> so essentially fava.publish(bobsBuilder), when routed, for whatever reason, to relay1, would try to go and find a relay1.com with state equal or below authenticated(bob) and, because none is found (because the relay1:authenticated(alice) simply does not match, it would create a new connection (i.e. relay1.com:connecting -> relay1.com:connected)
>
> you can think of relays connection's status as something like
>
> DISCONNECTED = 1
> CONNECTING = 2
> CONNECTED = 3 (i.e. unauthenticated)
> AUTHENTICATION_REQUESTED = 4
> AUTHENTICATION_REJECTED = ...
>
>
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

2026-09-01 15:50, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. This changes the 2026-08-31 10:32 idea that unauthenticated connections belong to whoever logs
in: a publish as Bob never uses a connection authenticated as Alice. The two status lists are a
sketch ("something like that").

> why on fucking eatth is there a poll involved????!

2026-09-01 19:52, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent's authentication loop woke every 250 ms to count holders. *Adjacent* (product): nothing
polls.

> why doesn't the transport just say "this connection just requested auth"?

2026-09-01 20:17, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had proposed announcing every new connection so the authentication owner could attend
to each; the agent then took this instead.

> "stop fava-auth exposing state/authenticated at all. Nothing outside it needs a second opinion about a connection." => yes, I agree; observe/publish shouldn't need to know anything about authentication, they just need to know i they tried to do something and it was stopped/limited by authentication, in which case they might listen for an authentication change in the relay status to retry in the same way that observe/publish need to know when a relay they wanted to req/publish to entered CONNECTED state.
>
> like a publish() might say, "I been told I need to publish to relay1.com, so I need to know when when relay1.com is in CONNECTED state", it just happen that it's already in connected state, but all publish() needs to know is "when relay1.com is in CONNECTED state transition state machine to send connection.event(\<payload>)" and the publish state machine has a thing that flips when it receives auth-required so that it goes back to "I been told I need to publish to relay1.com, so I need to know when when relay1.com is in CONNECTED state and in Authenticated(Bob)" and when/if relay1.com is in connected + authenticated(Bob) -> sends connection.event(\<payload>) again, if it goes into connected + authenticated_{failed,rejected} -> goes into terminal state "failed to publish because of xxx"

2026-09-01 22:07, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The first sentence is the agent's proposal, which the user quoted and agreed to. This narrows
item 3 of 2026-08-31 12:36: what a read or a write needs to know is that authentication stopped it.

> > the per-relay Vec is unbounded if an app authenticates as many accounts.
>
> Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always

2026-09-02 05:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The first line is the agent's warning, which the user quoted. *Adjacent* (product): no limit on
how many accounts authenticate to one relay.

> doesn't nip42 simply have to send an event into the relay? why does it need anything separate other than just publishing into that relay the signed event? this seems to be another way of just sending an event...

2026-09-02 22:17, Claude Code session `897fd61f-1354-46bb-b87b-247d2a26e349`. Asked about a writer method whose only production caller was the authentication owner.

> well but that's fucking stupid, the comparison with "is this for this socket connection" could be completely abstracted away, why does fava-auth need to know any of that? and plus, what if we send auth to a wrong relay? who cares? this should simply not have any protection whatsoever because who the fuck cares, seriously, all this machinery is unnecessary I'm pretty sure

2026-09-02 22:21, Claude Code session `897fd61f-1354-46bb-b87b-247d2a26e349`. An agent had argued that answering a challenge needs a compare-and-swap so the AUTH reaches the
connection that was challenged.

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
> …
>
> All this garbage is accruing insane complexity for absolutely no good reason when all this machinery should be insanely /simplify and /cohesive

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. *Adjacent* (scope, publications): which connection a publish uses follows the acting account.
The third example sends an event signed by Bob over a connection authenticated as Alice, the case
deferred on 2026-08-31 21:26.

> I truly don't understand what the complication is. If I say publish an event using Bob's account, how is it so fucking difficult? The moment it gets to publish, whatever fucking crate says, here are the relays. Here is the relay pool. Oh, I see that you wanna publish as Bob in relay one dot com. Okay. I'm gonna fucking give you the relay one dot com that is authenticated as fucking Bob. Oh, I don't have one. Oh, but I have a relay one dot com that is un authenticated. Okay. I will fucking use that. …

2026-09-03 06:23, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. Dictated. The rest of the message describes connecting when no connection exists
([fava-relay and fava-relay-pools](relays.md)). A minute later (06:24, same session) the user said this was a high-level
description of a design that should work, to be checked against the code base, not followed
literally.

> well it shouldn't be there at all
>
> and it should just say that the app should be able to provide some way to decide to authenticate to a relay or not, but don't mandate a closure

2026-09-03 10:07, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. An agent had proposed a paragraph counting the decisions an app makes at startup, one of them
"fava asks; the app answers" for AUTH.

> "Whether to authenticate to a relay is a decision only the app can make" => this is not completely correct, fava could (and should) provide some primitives to help
>
> for example fava could provide a primitive of "always_accept_authing_to_the_users_relays" which means that if the relay is in the user's 10002 or something like that we auto auth
>
> or "never_auth_to_blocked_relays_from_follows()"

2026-09-03 10:08, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The quoted sentence is the agent's. The two names are examples.
This changes the 2026-08-31 12:36 agreement that AUTH never happens automatically.

> … it should be perfectly possible to be offline, publish a kind:1 p-tagging someone's pubkey
>
> …
>
> Once we go online the publishing continues. Which might include all kinds of things like retrieving the p-tagged pubkey kind:10002 to get their list of relays (but this kind:10002 is just triggered by the outbox relay, not that publishing does anything to get it), connecting to the relay to publish it, handling relay authentication via the app policy if that's necessary, or handling connectivity failures with the destination relay, etc, etc. Again, all these things are not determined by the publishing code, they just might be triggered in their different local points that end up producing these types of effects.

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (publications): authentication happens where the relay asks for it, through the app's
policy, and the publishing code does not drive it.

> more large things we are missing in the pad -- each of these demands it's own careful investigation and consideration via deep reasoning subagents
>
> authentication.md -- how does authentication work, what triggers it, how does it trigger whatever was interested in consuming authentication in a relay …

2026-09-03 21:22, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. The questions this spec answers.

> … The MVP should be able to satisfy the requirements of ~/Work/mosaico project
>
> * 1 relay
> * nip-29 support
> * multiple keys signing events
> * no nip42 support needed
> * reactive queries …

2026-09-03 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Scoped the first implementation plan only; the same message was sent again on 2026-09-04 07:07.
NIP-42 was built later.

> would it be better to have like a "Cancelled" state instead of GaveUp? it could be Cancelled + reason like "user cancelled" or "attempts exhausted" or "authentication user rejected" or "relay restricted" or something like that?

2026-09-04 07:10, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. *Adjacent* (publications). Idea, not settled: an authentication refusal is one reason a delivery
ends.

> … if a publish fails because of X that should be of no concern to publish() [this is just ONE example of MANY], when whatever prevented the rest of the system from being in a state where a publish() can succeed, publish() should resume without it having to have ANY awareness of what was happening, all it knows is that it wants to publish eventX to relay1, anything outside that is completely irrelevant to it, but when eventX becomes publishable to relay1 then things proceed automatically (i.e. eventX gains a signature because the signer that was offline comes in and accepts signing it, or relay1 comes online, or we go online, or relay1 accepts our authentication, etc, etc)
>
> …
>
> in prior attemtps publish() had gained knowledge of "is the relay autheenticated?" "do we need authentication from the relay?" "is the relay connected", "is the signer present?" etc etc etc …

2026-09-04 11:32, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`. A goal objective. The same objective was injected again at 11:38.

> … some relays requiring authentication, queries might be reactive, there are different accounts that the app can switch from. Etc.
>
> …
>
>  .auth_policies([
>    AuthPolicy::AcceptUsersRelay.new(),
>    AuthPolicy::RejectUsersBlockedRelays.new(),
>    MyTUIApp::AuthPolicy.new()
>  ]) …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Asking for an API exploration; the startup sketch is illustrative. It lists shipped policies
and the app's own policy together.

> … 4. authentication policy as a constructable thing would be useful so that fava can ship some normal policies like "auto accept user's relays, etc. etc") and they are executed one by one, if a decision is returned by a policy that's the result, if no decision is made it continues to the next one, if none match it could have an explicit Fava::RelayAuthPolicy::Fallback({ always: 'reject' }) …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Notes on an agent's first API exploration.

> … 4. ok. "user's relay" is up to the policy implementation to define, of course, but what I meant by that was whatever is in the user's nip-65. …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Answering the agent's revision of item 4.

> … might change to AuthRequired -> we mark that route of publication as "auth-required" and adds a [on relay becomes authenticated by event.pubkey] -> relay.publish(signed_event) again
>
> …
>
> This is just a gross/coarse example, not to be taken literally. …

2026-09-10 08:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent* (publications): a write refused for authentication is sent again once the relay is
authenticated as the event's author. The same words were pasted into two other sessions minutes
later.

> … Connecting is not a state related to REQ! Writing is not a state related to REQ! receiving, authenticating, interrupted??!?!?! are you insane??!?!?!?! …

2026-09-10 18:52, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (relays): authenticating is not a state of a REQ.

> I had talked to you many times about the concept of using fava.scoped(…) as a way to set stuff like
>
> …
>
> Account to be used (in case relays are/might need AUTH, or for publishing …

2026-09-11 14:10, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (scope).

> … No req_as. The use of the account is just in case a relay demands auth so we may auth with that account
>
> …
>
> 9. Yes …

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. "No req_as" rejects
the agent's plan that `fava-relay` gain `req_as(account, ..)` so that REQs are shared only between
the same account. Item 9 answered an agent's question: "Events read over AUTH as Bob (for example a Verse private
group) are visible to Alice's scopes: **yes, visible**, since every account in one Fava belongs to
one local user." This changes the 2026-08-24 `QUERY-ACCESS-1` approval.

> … 2 yes, if a relay issues some authentication requirement because of a req the auth policy is enacted (with the account on the scope as the one the auth policy receives) …

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent asked whether the AUTH policy is asked before authenticating as a scope's account; it
had read the 15:42 message as the scope's account being the answer with no prompt. The policy is
asked, and receives the scope's account.

> … Scope::account shouldn't be `Current`, I don't know what that `Current` class is but it's wrong, it should be a signer or a session

2026-09-17 08:07, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. *Adjacent* (scope). Changed at 08:36 (the next entry): not to change anything for a wrong name; the scope names
an account by its public key; in the current design the scope carries the signer and its account is
the signer's public key ([fava-signer](signer.md)).

- An agent asked whether a scoped session should govern NIP-42 authentication as well as
  signing, recommending yes, with connections kept apart per session. The user answered "let's
  focus on minimal changes, don't change anything just because I use the wrong name like "Signer"
  or "Account" -- stay focused on the minimal possible change we can ship related to this scoped()
  thing -- I want to land things, not eternally expand the scope of things" (2026-09-17 08:36,
  Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`). That did not answer the question; the next
  quote does for reads.

> ok, what I want is more like this:
>
> …
>
> fava.scoped({ account: bob, sources: { exclusive_relays: [relay1, relay2], relays: [ relay1 ] } }.subscribe(....) -> receive events (authing as bob if one of the relay requires auth) from either relay1 or relay2, but only create a REQ demand on relay1 …

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. *Adjacent* (scope).

- The user pasted another agent's review of the scoped-defaults design, one of whose blockers was
  that scoped read authentication had no connection-isolation model (2026-09-17 11:12, Pi session
  `01a0af10-907f-765a-af35-b12fc1d4da15`; agent text). An agent then asked whether to keep separate
  read connections per `(relay URL, required account)`, recommending yes; the user answered "yes"
  (2026-09-18 10:14, same session). Reads under different accounts then shared no REQ, which
  changed, for reads, the 2026-09-11 15:42 "No req_as". The user reversed this on 2026-11-02 (the
  next entry): one connection per relay URL, unattributed until it authenticates.

> why would A imply one new socket to each relay per npub? wouldn't 5 read-only accounts use the same relay connection if they are all unauthenticated?

2026-11-02 09:08, Claude Code session `58f13296-a5d0-471a-b537-0b93a8c45981`. Answering an agent's
read-only scope design, under which each read-only account would open its own connection to every
relay.

> I think this is wrong; I think it should be unattributed until someone logs in on that connection
>
> socket1= app connects to relay1.com
> account alice, sub1= subscribe on relay1 with kinds:[1]
> account bob, sub2= subscribe on relay1 with kinds:[2]
> both subs continue running, both are on relay (relay1, unauthed)
> account bob, pub1= publish on relay1 -> relay1 rejects it saying it needs to authenticate to publish
> account bob, authenticates -> something in fava checks if socket1 can be authenticated -> is there non-bob activity in this socket right now? since yes (because of alice's sub1) -> socket2= new socket2 is opened ot relay1, authenticated, marked as (relay1, bob).
> account bob, pub2= publish on relay1 -> automatically goes to (relay1, bob) instead of (relay1, unauthed)
> account bob, sub3 = subscribe on relay1 with kinds:[3] -> automatically goes to (relay1, bob)
>
> we end up with sub1, sub2 running on socket1 and pub2 and sub3 on socket2
>
> the other possibility would be to authenticate socket1, alice's sub1 remains running but if alice tries to start any new activity on relay1 she would not find any relay with (relay1, alice) nor (relay1, unauthed) so it would create a new (relay, unauthed) connection.

2026-11-02 09:17, Claude Code session `58f13296-a5d0-471a-b537-0b93a8c45981`; the answers below
are from 09:41, same session. Asked whether this reverses the 2026-09-18 10:14 "yes" to separate
read connections per `(relay URL, required account)`, the user answered "yes". Asked which of the two possibilities to follow: "option 2; simpler wins". Asked whether work with
no account counts as another account's activity:

> if the default scope has bob's account then it all runs under bob's account, so it'd prefer (relay, bob) over (relay, unauth) -- if there's no (relay, bob) but there is a (relay, unauth) it uses (relay, unauth) -- it remains as (relay, unauth) until an authentication is needed

Asked whether a login or a relay challenge triggers the authentication: "whatever is simpler; the
idea is that it remains as (relay, unauth) until the socket becomes authenticated (not before)".
This changes A11 to A13, the connection choice in 2026-09-01 15:50 and 2026-09-03 06:11 ("a new
connection is made"), and the pool's key. NIP-42 wire and policy handling is built on this model
(A1–A19).

### Who acts, and how relays are used

> I have the feeling we've mixed on scope two separate things "who are we acting as (alice or bob)" and "how to interact with relays/cache" -- is that right?

2026-11-02, Claude Code session; exact id and UTC time unavailable. *Adjacent* ([fava-scope](scope.md)
A28): AUTH is answered with the account the operation resolved when it started, the one its
handle names or else the account logged in then. A held subscription keeps it after a switch.

### Build-time auth policies via `AuthContext`

- On 2026-12-03 10:06 UTC, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`, answering an
  agent's options to break the `Fava`–router ownership cycle, the user selected Option B: strict
  bottom-up runtime DAG with `AuthContext` below `fava-relay-pools`, removing
  `FavaRelayPools::install_auth_policies` and `AcceptUserRelays`'s `Weak<Inner>` (*Adjacent*:
  [fava](fava.md) A58, [fava-relay and fava-relay-pools](relays.md) A66). Answered by A1 and A19.

### No signer prop-drilling for NIP-42 AUTH

> like I think how ndk and rust-nostr do it would make more sense; a signature is gotten, then, once we have the signature we shouldn't need the signer at all anymore; if there's a need to nip42 auth to the relay that would be a concern of the codepath that deals with nip42

> option A sounds directionally correct. -- I'm assuming this should simplify things / reduce LOC?

> propdrilling the signer for the auth is fucking insane! the auth policy should take care of that!!!

> ok, let's go this simplified route -- this does mean that an app cannot show why an event hasn't been published yet (i.e. waiting on relay to connect, waiting on authentication, etc) -- but that's an ok trade off until we need it if it simplifies things

2026-12-06, Antigravity conversation (exact UTC time unavailable). An agent presented options to
stop retaining ephemeral signers in `fava-publications` and asked whether to remove signer
prop-drilling workspace-wide so operations pass only `Option<PublicKey>` and auth policies obtain
signers themselves; the user agreed. This supersedes the earlier agent decisions in A4, A5, and A19
that prop-drilled signers through relay operations and challenges.

## Assumptions

- A1. An ordered chain of `AuthenticationPolicy` values per `Fava`, supplied via
  `FavaBuilder::auth_policies(...)` (each element a `PreparedAuthPolicy` evaluated with
  `&AuthContext`) and passed to `FavaRelayPoolsBuilder::auth_policies(...)` at pool build time
  inside `FavaBuilder::build()` — before `fava-subscriptions`, routers, `fava-routing`, and
  `publications.start_delivery()` are constructed ([fava](fava.md) A4, A56, A58;
  [fava-relay and fava-relay-pools](relays.md) A66). Every `Relay` created by `fava-relay-pools`
  receives that immutable chain via `Relay::builder(url, transport, input).auth_policies(...)`, for
  reads and writes alike. Policies evaluate sequentially: the first `Some(decision)` wins, `None`
  continues to the next policy, and reaching the end declines. No query, subscription or
  publication carries a policy of its own.
- A2. Construction defaults to an empty policy list (`[]`), which declines every challenge until
  `FavaBuilder::auth_policies(...)` (or `RelayBuilder::auth_policies(...)`) supplies policies: an
  app that gives no policy never authenticates. `fava-relay` also ships `Decline` (which returns
  `Some(AuthenticationDecision::Decline)`) for an explicit fallback at the end of a chain. The user
  did not say what happens without a policy.
- A3. The policy is a trait with one method, `decide`, that takes an `AuthenticationChallenge` and
  returns a future of `Option<AuthenticationDecision>` (`AuthenticationDecisionFuture`). Returning
  `Some(decision)` stops chain evaluation; returning `None` falls through to the next policy. An app
  that asks its user returns a future that completes when the user answers; the connection keeps
  working meanwhile. Ignoring a challenge means returning a future that does not complete: what
  waits keeps waiting. There is no `Defer` decision, no registry of pending challenges and no
  signal announcing them, although the user agreed to a `Defer` decision and a pending-demand
  signal on 2026-08-30 19:38, and on 2026-08-31 12:36 that the app can see which relays are
  currently asking and answer any of them.
  Open: whether the app must be able to list the relays currently asking and answer any of them
  outside the policy call, as agreed on 2026-08-31 12:36; on master it cannot.
- A4. Built in `fava-relay` (reconciled 2026-12-06). `AuthenticationDecision` is
  `Authenticate { signer: Arc<dyn Signer> }` or `Decline`, returned as
  `Option<AuthenticationDecision>` from `AuthenticationPolicy::decide`: the policy owns obtaining
  the signer to authenticate with (for example from `AuthContext::session()`, app key storage, or
  interactive sign-in). Operations never prop-drill a signer into `fava-relay`. The account is
  `signer.public_key()`.
- A5. Built in `fava-relay` (reconciled 2026-12-06). `AuthenticationChallenge` carries `relay`
  (`RelayUrl`), `challenge` (`String`, the challenge text sent in `["AUTH", "<challenge>"]`), and
  `account` (`Option<PublicKey>`, the acting account of the refused or unanimous active work, if
  any, A11). It carries no `signer`, `attempt`, or `generation` field.
- A6. Every challenge a connection receives reaches the policy, whether or not an
  account, a pending send or an open REQ is waiting. The user said "we should always
  be listening for auth challenges and applying the auth policy the app wants for it"
  (2026-08-31 10:29) and "even if the app had no signers, we would still need to run the
  authentication policy of the app" (2026-08-31 10:32). The only exception is A8's: after the
  policy declines with no account, it is not asked again on that connection.
- A7. A challenge is answered as soon as the policy agrees, before any `auth-required:` refusal,
  because some relays leave events out for an unauthenticated connection without saying so.
- A8. Built in `fava-relay`. The policy chain is evaluated once per challenge for a candidate
  identity. When it declines (or returns `None` through the end of the chain) with no account, it is
  not asked anonymously again on that socket; named-account work can still authenticate the socket.
  When it declines a named account, or signing fails for that account, it is not asked about that
  account again on that socket, and that account's waiting REQs and sends end with their
  `auth-required:` messages while other accounts' waiting work can still trigger evaluation. After
  an `AUTH` the relay accepts (`OK true`) or refuses (`OK false`), the socket answers no further
  challenge. All of this lasts until the transport disconnects, which resets the challenge,
  authentication state and decline sets and drops any in-flight policy or signing future.
- A9. Built in `fava-relay`. A new `AUTH` frame while policy evaluation, signing, or `AUTH` `OK` is
  already in progress (or after `AUTH` has settled) only replaces the stored challenge text. A
  policy call or signing in progress, and an `AUTH` already written, complete normally; if the relay
  refuses that `AUTH`, its `OK false` ends what waited with the relay's message (A14). A reconnect
  drops the policy or signing future in progress and starts over (A8). There is no `generation`
  counter or guard for replaced challenges.
- A10. Built in `fava-relay` under the user's under-validate rule. The signed kind `22242` event is
  written verbatim as `ClientMessage::Auth(event)`; `fava-relay` does not check its kind, author,
  id, signature or tags, and trusts the `signer.public_key()` returned by the policy without
  refusing mismatches against `challenge.account`. A signer error counts as a decline for the
  challenged account (and the signer's account), and nothing is written.
- A11. **Single-socket `Relay` with pool-owned multi-`Relay` selection per URL (2026-11-02;
  reconciled 2026-12-02).** `fava-relay::Relay` is strictly single-socket (one WebSocket
  connection, one `Connection` state, one `RelayAuthState`) and never multiplexes sockets
  ([fava-relay and fava-relay-pools](relays.md) A1). `fava-relay-pools::FavaRelayPools` pools
  single-socket `Relay` instances per canonical `RelayUrl` (`by_url: BTreeMap<RelayUrl, Vec<Relay>>`,
  exposed as `relays() -> Live<Arc<[Relay]>>`) and exposes
  `FavaRelayPools::relay(url, account: Option<PublicKey>) -> Relay`. A `Relay` starts unattributed
  (`RelayAuthState::Unauthenticated`) and stays shared across any number of accounts until it
  authenticates. When it authenticates in place as Bob (`Authenticating(bob)` /
  `Authenticated(bob)`), it becomes attributed to Bob. A scope's account never opens a separate
  socket by itself, and a relay that never asks for AUTH stays on one shared `Relay` regardless of
  how many accounts use it. This preserves the 2026-11-02 reversal of the 2026-09-18 10:14 "yes" to
  separate read connections per `(relay URL, required account)`. Authenticating needs an account,
  which is the account of the work the relay refused, the unanimous active work on proactive `AUTH`,
  or the policy's pick when that work names none (agent decision, replacing "required account").
  Single-socket NIP-42 wire `AUTH`, policy evaluation, public `Relay::authentication()`, and
  pool-owned multi-`Relay` selection are all built.
- A12. **Choosing the `Relay` (pool-owned selection).** `FavaRelayPools::relay(url, account)`
  delegates attribution matching to `Relay::account_match(account) -> RelayAccountMatch`. On
  lookup, the pool prunes redundant extra `Connection::Disconnected` and `Relay::is_idle()`
  `Relay`s for `url` (always keeping at least one `Relay` per known URL), then selects:
  1. The first `ExactAccount` match (`account == Some(x)` and the `Relay` is `Authenticating(x)`
     or `Authenticated(x)`).
  2. Otherwise the first `Unattributed` match (`Unauthenticated`, `Requested`, or non-terminal
     `Rejected` not declined for `account`).
  3. Otherwise creates, stores, publishes, and returns a fresh unauthenticated `Relay` for `url`.
  `fava-subscriptions` passes the scope's resolved acting account
  (`scope.session().map(Session::public_key)`, which falls back to the default scope's session),
  and `fava-publications` passes the publishing session's account (`PublicationRecord.session`),
  not the event's author (`event.pubkey`) for pre-signed events. Work with no account (`None`) uses
  an unattributed `Relay` (agent decision). Work as account X never uses a `Relay` attributed to
  another account (`Incompatible`).
- A13. **Authenticating (2026-11-02, "option 2; simpler wins").** When a connection authenticates
  as Bob, it is authenticated in place and becomes `(relay, Bob)`. Other accounts' REQs already on
  it keep running. New work from those accounts does not go there (A12). The user's other
  possibility, opening a second socket for Bob when the first carries non-Bob activity, is not
  followed. What triggers the authentication is whichever is simpler to build, a login or a relay
  challenge or an `auth-required:` refusal; the connection stays unattributed until it
  authenticates, not before.
- A14. Built in `fava-relay`. When `AUTH` does not happen (the policy declines or returns `None`
  through the end of the chain, signing fails, or the relay answers the `AUTH` with `OK false`),
  what was refused on that socket ends with a message: a waiting `Req` becomes
  `ReqState::Closed(message)` (and fires `on_closed`), and a waiting send resolves to
  `SendOutcome::Refused { message }`. On policy decline or signing error, each waiting operation
  receives its own `auth-required:` message and only that account's waiting work ends; on relay
  `AUTH` `OK false`, all waiting work on that socket ends with the relay's refusal message. Nothing
  else marks the ending as authentication.
- A15. Built in `fava-relay`. When the relay accepts the `AUTH` with `OK true`, `RelayAuthState`
  becomes `Authenticated(account)`, every open `REQ` on that socket is written again under its
  existing subscription id (not only the refused ones), and waiting sends are written again.
- A16. Built in `fava-relay`. A send waiting for authentication has no reply deadline; it waits as
  long as the policy decision, signing, and `AUTH` `OK` take, while unrelated reads and sends keep
  running on the socket.
- A17. Built in `fava-relay`. `fava-relay` constructs the unsigned NIP-42 kind `22242` (`KIND_AUTH`)
  event (`relay` and `challenge` tags, `Timestamp::now()`, `compute_id`) and signs it directly
  through `fava-signer`'s `Signer::signature` using the signer the policy returned (A4); a remote
  signer that cannot answer yet leaves it pending in the signer, with no timer. It is written only
  as a `ClientMessage::Auth` frame on the socket: it is not published, not a publication, and not
  given to `fava-events`.
- A18. **Public per-socket authentication state on `Relay` (reconciled 2026-12-02).**
  `fava-relay::Relay` exposes its single socket's live NIP-42 authentication state via
  `Relay::authentication(&self) -> Live<RelayAuthState>`, where `RelayAuthState` is
  `Unauthenticated | Requested | Authenticating(PublicKey) | Authenticated(PublicKey) | Rejected(String)`
  ([fava-relay and fava-relay-pools](relays.md) A19). It starts `Unauthenticated` on creation,
  transitions through `fava-relay`'s built NIP-42 state machine, and resets to `Unauthenticated` on
  every transport disconnect. Because each `Relay` is strictly single-socket and
  `FavaRelayPools::relays()` returns `Live<Arc<[Relay]>>`, apps and `examples/fava-repl` inspect
  each socket's connectivity and authentication state directly without multi-socket aggregation. A
  `Req`'s state and a publication's per-relay outcome carry no authentication state
  (`fava-subscriptions` and `fava-publications` do not inspect `Relay::authentication()`, confirmed
  as an acceptable trade-off on 2026-12-06).
- A19. Built directly in `fava-relay` using `fava-signer` (reconciled 2026-12-06) — there is no
  `AuthenticationSigner` adapter seam in `fava`. `fava-relay` owns wire `AUTH`, `RelayAuthState`,
  `AuthenticationChallenge`, `AuthenticationDecision`, `AuthenticationPolicy`, `Decline`, ordered
  policy chain evaluation, and kind `22242` event construction and signing. `fava` ships
  `AuthContext` (`events()`, `observations()`, read-only `session()`), `PreparedAuthPolicy`
  (`PreparedAuthPolicy::new(Fn(&AuthContext) -> P)`), and `AcceptUserRelays` (auto-authenticates to
  relays in the logged-in account's NIP-65 kind `10002` list queried through `FavaObservations`,
  resolving the signer from `AuthContext::session()` and holding `observations` and `session`
  directly with no `Weak<Inner>`, [fava](fava.md) A58), alongside `Decline` re-exported from
  `fava-relay`. `fava-subscriptions` and `fava-publications` forward acting account
  (`Option<PublicKey>`) only, never signers, and never handle `AUTH`.
- A20. Which account read an event on an authenticated connection is not recorded.

## Design

### The policy

An app decides `AUTH` through an ordered chain of `AuthenticationPolicy` values supplied via
`FavaBuilder::auth_policies(...)` (each element a `PreparedAuthPolicy` built from `&AuthContext`)
and passed into `FavaRelayPoolsBuilder::auth_policies(...)` at pool build time before
`fava-subscriptions`, routers, and publication delivery start (A1, [fava](fava.md) A58). With no
policies configured, `Fava` defaults to an empty chain that declines every challenge (A2); `fava`
ships `AuthContext`, `PreparedAuthPolicy`, and `AcceptUserRelays` (NIP-65 kind `10002`) and
re-exports `Decline` from `fava-relay` (A19). The policy is a trait, not a required closure:
`decide(AuthenticationChallenge)` returns a future of `Option<AuthenticationDecision>`
(`Some(Authenticate { signer })`, `Some(Decline)`, or `None` to fall through to the next policy; A3,
A4). The challenge carries `relay`, `challenge`, and `account` (no `signer`, `attempt`, or
`generation`, A5). A policy that asks the user completes its future when the user answers; the
connection keeps reading and writing meanwhile. A policy that never completes leaves what waits
waiting (A3).

### When a challenge is answered

`AUTH` is handled inside the single-socket `Relay` connection in `fava-relay` that received the
challenge ([fava-relay and fava-relay-pools](relays.md)); `fava-subscriptions` and
`fava-publications` forward acting account (`Option<PublicKey>`) only, never signers, and do not
handle `AUTH` (A19). A relay's `AUTH`
frame stores the challenge on its connection. The policy chain is asked at once (A6), without
waiting for a refusal (A7). A `CLOSED` or `OK false` with an `auth-required:` message makes the
refused `REQ` or send wait for authentication when the socket can still authenticate for that
account; otherwise it ends immediately with the relay's message (A14).

When a policy returns `Authenticate { signer }`, `fava-relay` builds the kind `22242` event and
signs it directly through `fava-signer`'s `Signer::signature` (A17), then writes it verbatim as a
`ClientMessage::Auth` frame without re-verification (A10). The relay's `OK` for that event settles
it:

- `OK true`: the socket transitions to `Authenticated(account)`. Every open `REQ` on it is written
  again under its existing subscription id, and the sends that waited are written again (A15).
- `OK false`: the socket transitions to `Rejected(message)` and all waiting work on it ends with
  the relay's message (A14).

A policy decline, reaching the end of the chain with `None`, or a signer error transitions the
socket to `Rejected(...)` and ends that account's waiting work with each operation's
`auth-required:` message (A14). A new `AUTH` frame while evaluation, signing, or `OK` is in progress
only replaces the stored challenge text (A9). A transport disconnect drops in-flight policy or
signing futures and starts the socket over (A8).

### As whom

Each `fava-relay::Relay` owns strictly one socket, starting unattributed
(`RelayAuthState::Unauthenticated`), while `fava-relay-pools::FavaRelayPools` pools `Relay`
instances per canonical URL (A11). Unauthenticated work across any number of accounts shares one
`Relay` per URL. On lookup, `FavaRelayPools::relay(url, account)` prunes redundant disconnected
idle extra `Relay`s for that URL (always keeping at least one `Relay` per known URL) and selects
`ExactAccount` → `Unattributed` → a newly created unauthenticated `Relay` (A12). `fava-subscriptions`
passes the scope's resolved session account ([fava-scope](scope.md)) and `fava-publications` passes
`PublicationRecord.session`. When a `Relay` authenticates in place as Bob it becomes Bob's; REQs
other accounts already hold on it keep running, Bob's future lookups reuse it, and other accounts'
new lookups cause `FavaRelayPools` to spawn a fresh unauthenticated `Relay` (A13). Reads and sends
follow the same rule, and a send authenticates as the publishing session's account.

### What waits, and how it ends

Nothing that waits for authentication knows about it: a REQ stays open, a send stays
unanswered, with no deadline (A16), until the connection authenticates and writes it again, or
authentication does not happen and it ends with the relay's message (A14). A publication records
that relay's answer as refused ([fava-publications](publications.md)). A REQ's state has no
authentication value ([fava-subscriptions](subscriptions.md)).

### What the app sees

Each single-socket `Relay` exposes `Relay::connection()` (where a reconnect is visible) and
`Relay::authentication() -> Live<RelayAuthState>` (`Unauthenticated`, `Requested`,
`Authenticating(PublicKey)`, `Authenticated(PublicKey)`, `Rejected(String)`), starting
`Unauthenticated`, driven by `fava-relay`'s NIP-42 state machine, and resetting to `Unauthenticated`
on every disconnect ([fava-relay and fava-relay-pools](relays.md), A18). `FavaRelayPools::relays()`
exposes `Live<Arc<[Relay]>>` so apps inspect every pooled socket directly. Events read over `AUTH`
are stored in `fava-events` and visible to every scope, whatever account read them (A20).

### Requested, not met by master

The user decided these; master does not do them.

- A shipped policy refusing relays blocked by follows (`never_auth_to_blocked_relays_from_follows`,
  2026-09-03 10:08): undefined (whose blocked-relay list it reads has not been specified), so not
  built. The ordered policy chain (`FavaBuilder::auth_policies(...)`), `AcceptUserRelays` (NIP-65
  kind `10002`), and `Decline` are built (A1, A2, A19).
