# Where SPEC.md and what he said diverge

A work list for editing `SPEC.md`. Ordered worst first: contradictions of things he settled
emphatically, then things listed as unsettled that he actually settled, then things he was
emphatic about that are simply absent, then things stated too weakly.

Citations are `fava:NNNNN` / `nmp:NNNNN` into `tmp/fava-utterances.md` and `tmp/nmp-utterances.md`.
Where a quote is an agent's wording that he explicitly endorsed rather than his own, it says so.

---

## 1. "Three decisions, and no others" is wrong — the app also supplies an auth policy and session persistence

**Where.** "Starting up".

**What SPEC.md says.** "There are three decisions, and no others: where things are kept, which
relays to begin with, and which routers decide where things go."

**What he said.** On the auth policy — "About rendering the prompt; that's what the auth policy
should do, isn't it? Fava….auth_policy( some callback the app registers that gets called when a
decision is made) isn't that what we had decided?" (fava:48004), after ruling that it does not
belong at the query level: "the execution of a policy at the query level is kinda weird; that
means we'd have a separate policy for the publishing path -- I think the policy should be
something at the fava engine level and the app decides when to say yes" (fava:40189).

On session persistence — "how about NMP access a session.restore() and a session.save() -- apps
provide some kind of callback or interface or soemthing that NMP calls when there's a change in
session payload (i.e. a new signer is added, or a signer is removed (i.e. logged out), or the
active pubkey changes), and the app calls session.restore() with the payload, and the app is in
charge of saving/restoring the payload in whatever storage it wants." (nmp:32099), with the
boundary "NMP shouldn't overstep on how to store it (i.e. shouldn't require storing a private key
in some very secure storage that might require biometrics or shit like that; it should be up to
the developer to choose" (nmp:31818).

**The fix.** Either make it five decisions — storage, relays, routers, the auth policy callback,
and the session save/restore callback — or drop the "and no others" claim. Note that session
payload is the app's to store, unlike the cache and the pending store, which fava owns.

---

## 2. "No protocol, decoder, applier, or capability is ever named at startup" breaks recovery of pending edits

**Where.** "Starting up" → "What this requires".

**What SPEC.md says.** "No protocol, decoder, applier, or capability is ever named at startup."
And: "Starting against storage that was used before recovers what was there — including work that
was signed and had not yet reached every relay it was headed for."

**What he said.** He pasted an agent's registration design and asked for it to be proposed as-is:
"1. fava-simple-groups provides an opaque implementation that answers: 'I handle kind 10009.' …
4. When publishing or recovering a kind-10009 edit, Fava looks it up and invokes it. … The only
unavoidable requirement is that the simple-groups implementation be made available before
recovery. If even that explicit capability selection should disappear, Fava needs an intentional
self-registration mechanism. … can we /opsx:propose this in this changes you're working with as
well?" (fava:37331). His own simplification of the same mechanism: "can't when the app calls
something like save_simple_group()… the edit intent save the kind number that function affects?
And then when it's going to be applied, even after restart or whatever it says uses that to find
what editapplier needs to be user?" (fava:38078). Against the alternative: "oh, no, you'r saying
that nmp would need to depend on ALL crates that provide this replaceable event functionality???
nah, that's not gonna fly -- obviosuly! that's the opposite of the design we want!" (nmp:25225).

**The fix.** Recovering a pending *edit* needs whatever owns that kind to be present before
recovery runs. Either state that a capability crate being linked in is what makes it available
(no naming at startup, self-registration), or admit that this one case is the exception. The
document currently promises both and cannot have both.

---

## 3. Two other ways of saying who acts, in a section that claims there is only one

**Where.** "The shape of it".

**What SPEC.md says.** "Naming an account is the only knob. There is no other way to say who is
acting." Yet the same section shows `let evt = fava.with_account(bob).sign(note); fava.publish(evt);`
and "Changing something that already exists" opens with `let follow = bob.follow(alice);`.

**What he said.** On builders pinning an author — "None of they should pin the author; at least I
don't think either should do that. Is there a reason they are pinning the author explicitly?"
(fava:38562); "why is author required? what does it use it for?" and "so invite could perfectly
not include it and it would be picked up like any normal event builder when it publishes, right?
I'm pretty sure it doesn't belong there" (fava:37068, 37090); "the removing author being required
from event builder is wanted" (fava:46420). On capability crates doing it — "capabilities (if by
that you mean nip29, nip02) shouldn't be determining the author themselves, that's not DRY, nor
SRP, it should be the underlying mechanism (event builder I guess?) that does that; not redoing
the same fucking code in a million places" (nmp:84579). And the governing ruling: "This shit is
unnecessarily complicated. Eliminate ALL other ways of specifying an account other than
fava.with_account(bob). Not specifying it means it uses the current logged in account."
(fava:55350).

On sign-here-send-there specifically, he deferred it rather than blessing it: "allowing an app to
say 'publish this as bob, send it through Alice's authed relay connection' though that kind of
stuff is very very narrow and can be delayed if it's hard to do" (fava:46420).

**The fix.** Write the follow example as `fava.with_account(bob).publish(follows.add(alice))` or
similar — the capability produces the edit, `with_account` says who. Move the standalone
`fava.sign()` / send-over-another's-connection example out of the headline section and mark it as
a narrow case that may not exist.

---

## 4. Work that outlives the process is described as signed-only; unsigned work is the harder half

**Where.** "Work that outlives the process", and "Signers".

**What SPEC.md says.** "A signed event that has not reached every relay it was headed for is not
forgotten when the app restarts." / "the event was already signed, so its id is what it always was
-> on restart the app finds it by that id". Nothing about what the app sees while a signature is
still pending.

**What he said.** Correcting exactly this claim: "'There is one unavoidable boundary: if the
signer is unavailable offline, NMP can durably accept the operation, but it cannot put an unsigned
fake event into an ordinary LiveQuery.' this is incorrect; we already put sig: "0000000..." while
the remote signer responds; I'm very confident this is something you told me you had already done
somewhere else (although I wish the sig wasn't a bunhc of 0000 but rather either null or "" or
something like that or even explicitly "signature-pending")" (nmp:38996). The motivation: "if we
are offline and we attempt to publish an event and we are using a nip46 signer, we need to
distribute the unsigned event … if I say 'hello' in a chat, while offline, it should show up on
anything that has an nmp.observe() that matches it. But, obviously, it must carry the right
pubkey, even though I don't have a signature yet" (nmp:31578). And no app-side workaround: "Do not
add an app-local optimistic write mirror. Pending writes must eventually arrive through NMP's
canonical store path" (nmp:10291).

**The fix.** Say that a publish whose signer has not answered is durably accepted, and that the
event appears immediately in every matching observation carrying the real pubkey and an explicitly
pending signature. Say that its id is not known until it is signed — which is also the answer to
"whether the app can tell which version its change was applied to" (nmp:23993: "did my write intent
for event id 1 publish?" → "yeah, it's event id is actually 'yyy'").

---

## 5. AUTH is presented as a publishing special case; it is not, and the latest ruling deflates the machinery

**Where.** "Sending events".

**What SPEC.md says.** "If the relay answers with `auth-required:` and a NIP-42 AUTH challenge,
the publish parks until that is answered". AUTH appears nowhere else in the document.

**What he said.** "what I'm saying is that nip42 support is not just for fucking publishing"
(fava:39845); one policy, both paths: "the execution of a policy at the query level is kinda weird;
that means we'd have a separate policy for the publishing path -- I think the policy should be
something at the fava engine level and the app decides when to say yes" (fava:40189). Who may know:
"observe/publish shouldn't need to know anything about authentication, they just need to know i
they tried to do something and it was stopped/limited by authentication, in which case they might
listen for an authentication change in the relay status to retry in the same way that
observe/publish need to know when a relay they wanted to req/publish to entered CONNECTED state."
(fava:50844). Who is authenticated as whom is the policy's call: "let the app auth policy determine
what pubkey is used to authenticate" (fava:49328). Per-case, at the app: "can the app support
showing the user a questions 'hey, do you want to authenticate to relay x?' and hand down that
decision back to nmp with whatever the user said on a per-case basis?" (nmp:35139), and the
consequence of no: "if the app decides we dont auth then that publishing responsibility is
terminated with the auth failure" (nmp:92765).

His last word, which deflates the mechanism further: "doesn't nip42 simply have to send an event
into the relay? why does it need anything separate other than just publishing into that relay the
signed event? this seems to be another way of just sending an event..." (fava:55925) and "what if
we send auth to a wrong relay? who cares? this should simply not have any protection whatsoever
because who the fuck cares, seriously, all this machinery is unnecessary I'm pretty sure"
(fava:55946).

**The fix.** Move AUTH out of "Sending events" into its own short section: a REQ can park on
auth-required exactly as a publish does; one app-registered policy answers both, per relay and per
case, and it also chooses which pubkey authenticates; a "no" terminates that particular
read or write with an auth failure. Say that answering AUTH is just publishing an event to that
relay, not a subsystem.

---

## 6. The relay connection model is missing, and "an anonymous one" renames something he already named

**Where.** "The shape of it" and "What the app can find out".

**What SPEC.md says.** "sent over that account's connection to each relay, or an anonymous one",
and `fava.relay("wss://relay.damus.io") // connected? authenticated as whom?`.

**What he said.** He wrote the model: two ladders — "connectivity status: DISCONNECTED = 1 /
CONNECTING = 2 / CONNECTED = 3 (i.e. unauthenticated) / AUTHENTICATION_REQUESTED = 4" plus an
authentication status of requested / rejected / authenticating / authenticated — and identity as
part of connection identity: "if socket 1 is authenticated as alice, and the current account is bob
-> fava.publish(bobsBuilder) would not find a relay1:unauthenticated nor a
relay1:authenticated(bob), so from it's perspective there is no relay1 connection active … it would
create a new connection" (fava:49358). The name is settled and the alternative was banned: "if
authenticated the relay connection transitions from "Unauthenticated" (NOT FUCKING "PUBLIC" Live
you've been fucking using) to Authenticated(bob)" (fava:48809). Reset is app-visible: "obviously
anything should be able to know 'the connection to this relay was reseted' as a first class
citizen... aren't these things like fucking mega obvious???" (fava:45748). And it is the model for
everything else: "removal of ANY polling, ANY arbitrary limitation, relay connectivity as state
machines should be the model to follow in everything that makes sense to apply" (fava:54940).

**The fix.** Add the connection states and the rule that a connection is identified by relay plus
who it is authenticated as, so publishing as bob never rides alice's authenticated socket. Say a
connection reset is something the app can observe. Replace "an anonymous one" with
"unauthenticated" — he banned "public" for this and named it himself.

---

## 7. "What happens on a relay that never answers" is listed as unsettled; he designed it

**Where.** "Not settled yet".

**What SPEC.md says.** "What happens on a relay that never answers."

**What he said.** "we need to have a way to kick out writes that are waiting for a relay to show up;
i.e. if a write intent wants to publish to r1,r2,r3 and r3 has been unreachable for a month, we
can't let that write intent feel "incomplete" -- there should be a point where that write intent
says "yeah, kinda done, we couldn't publish to r3" -- particularly important: if we're publishing
to r3 because we p-tagged user1, who has in their nip65's read relays r2, r3, r4, r5, then we could
say "ok, we wanted to publish to r2 and r3 so user1 would see it, we tried r3 but it wasn't
accessible, so then we swapped to try r4, r5" none of them were reachable, so fuck that guy, he
only gets it on r2. Like, this example would require not even trying too hard for r3, r4, r5: we
try r2 and r3: r2 succeeds, r3 is unreachable so we immediately try r4,r5 -- all three are still
unreachable, maybe we try literally a single time more later for r3,r4,r5, but if they are all
unreachable we say "ah ok, good enough"" (nmp:69237). Also "what would be the right design to
prevent trying to reach a relay forever that's is permanently offline? give me some DIFFERENT
suggestions" (nmp:69181) and "the GaveUp will have to include an offline relay forever, but once
that's fixed the deletion of old write intents that are properly terminated will be automatically
fixed in that case too" (nmp:68051).

**The fix.** Move it out of "Not settled yet" and into "Sending events": a per-relay destination
can end in "gave up", substitution to the next relay in that person's list happens immediately on
unreachability, and a publish reaches "good enough" — terminal, deletable — without every
destination succeeding. What is *not* settled is the arithmetic of "a single time more later";
say that rather than invent it. Note the tension with fava:48004 ("The retry must NOT complete
until there is a finality on the decision") — no giving up on a relay that is *answering*, only on
one that cannot be reached at all.

---

## 8. "What a description of events wanted can actually say" is listed as unsettled; only one corner of it is

**Where.** "Not settled yet".

**What SPEC.md says.** "What a 'description of events wanted' can actually say."

**What he said.** He has a model and pushes back when agents invent another: "is this
then_each_followed_person and then_each_saved_group something you made up now??? I've had this
discussion on the right DSL many times and it didnt look like that at all" (fava:3880). The shape,
in his notation: "LiveQuery(kinds:[30023], authors: [<LiveQuery(kinds:[3],
authors:[$currentPubkey])>])" (nmp:38608) and "it should essentially be equivalent to a LiveQuery of
REQ kinds:[39000,39001,39002], "#d": [< REQ kinds:[39002], "#p": [ < REQ kinds: [3], authors:
[$currentPubkey] ] >]" (nmp:32096). The canonical example he keeps asking for: "let's make a feed of
'all chat messages of all groups the people I follow have in their 1009' -- put that as the first
example" (fava:3846), "use a reactive $current pubkey in your example" (fava:3902), "and remove all
these fucking .limit() bullshit" (fava:3908).

Two things SPEC.md's reactive section lacks entirely. Nested output needs cleaning before it feeds
the next level: "the output of a live query that gets fed into another reactive query needs more
richness than just 'extra tag x' -- more like a map/reduce style? for example kinds:[3],
authors:[$currentPubkey] might come (and does come) with broken pubkeys like [ "p", "_@f7z.io" ]
from broken clients" (nmp:32855) — and that reduction must not be a closure: "a closure (if that's
what we're doing now) had very terrible implications in terms of performance, and in terms of
crossing the ffi thing" (nmp:33109).

What *is* open, in his own words, is per-branch relay scoping: "but isn't a Query() able to say 'on
this relay'?" (fava:3747), "ah what we can do is aggregate two queries into a single feed I guess?
feed = [ Query....from_relays([relay1]), Query.....from_relays([relay2])]" (fava:3778), "so
fava.observe() can only carry a single Query() ?" (fava:3807).

**The fix.** Replace the "Not settled yet" line with the narrow open question — whether one
observe can carry more than one query, so different branches can be scoped to different relays.
Add the nested-REQ example and the map/reduce cleaning step (declarative, not a callback) to
"Reactive queries".

---

## 9. Four more "Not settled yet" entries he already settled

**Where.** "Not settled yet".

**What SPEC.md says, and what he said.**

- *"Whether a signer that has gone away for good is distinguishable from one that is merely
  unreachable, and who decides."* He deleted the category: "all this runtime-attached business
  sounds completely made up, like all those cases, even if they were true and there was some
  hardware thing that the app needs to re-expose, then that's literally the same as a nip46 signer
  that is not currently reachable; the account is still known, it's part of the restored sessions,
  it's just the signer is currently "down" or whatever, but this "runtime-attached" is ltierally
  stupid and made up. Even if its callback attached, then the crate that implements this made up
  nmp-totally-fake-ios-hardware-signer crate should expose something to allow the ios app to
  provide again the closure. But again, this is all made up." (nmp:45249). There is no
  "gone for good" — there is down, and the crate re-exposes it.

- *"Whether an app can ever say 'replace the whole thing' deliberately, and how that is kept
  distinct from failing to see the prior."* He put the wipe in the list API himself: "Perhaps the
  API semantic should be list.reset() (wipe it), list.add(item, encrypted=false), list.remove(item),
  list.save()" (nmp:38621).

- *"How a higher-level thing carries relays, groups, or replies without growing a builder chain"*
  and *"What an app does when it wants a protocol crate's thing with one extra tag on it."* Both
  answered by extension: "can't simple-groups like 'extend' the EventBuilder thingy? …
  EventBuilder::new(kind(1)).simple_group(group1).simple_group(group2)" (fava:25820) and "no, after
  simple_groups it must remain an event builder -- why does it need to turn into a wrapper?"
  (fava:25947). An extra tag is the raw-tag overload: `.tag(["something made up", "value"])`
  (fava:32180).

- *"What groups look like from here."* Groups are ordinary queries with host scoping plus a typed
  management surface: "the groups.observeAll() should just be, mostly, a wrapper around
  nmp.observe(), using the LiveQuery stuff" (nmp:32096); the saved-group list is an ordinary
  replaceable-list edit — "list = nmp::nip29.list(); list.add_group('groupid', ['relay',
  'relay2']); list.add_relay('relay3'); list.save()" — reconciled "without nip29 crate having to do
  anything" (nmp:38608); and, in a rewrite brief he sent, "A typed NIP-29 management API: one
  typed owner for the full group lifecycle (create, edit metadata, invite, join, add/remove/admin,
  archive, delete) so consumers never construct magic kinds (9007/9002/9009/9021/9001) or raw
  protocol tags" (fava:28991). What
  stays open is only per-group host scoping in a single feed, which is the same open question as
  item 8.

**The fix.** Delete these four lines and write the answers into the relevant sections. Keep only
the per-group-host-scoping remainder, folded into item 8's open question.

---

## 10. Event lifecycle and verify-once are absent, and he called them load-bearing

**Where.** Missing entirely.

**What SPEC.md says.** Silent. No mention of signature verification, kind 5 deletion, expiry,
supersession, or out-of-order arrival.

**What he said.** "Keep NMP's governed semantics (validation, replaceable supersession, kind:5,
NIP-40 expiry, coverage/GC) and its crash-atomic single-Database write transaction (events +
indexes + outbox commit together). These are load-bearing" (nmp:7272). Ruled individually:
"REQ-evt-006: Leave up to the apps; but when we ingest a kind:5 (or when we publish one from the
app itself), the ingestion of the kind:5 that deletes events (assuming they are deleted by the same
owner, i.e. pubkey1 can't delete pubkey2's event), the kind:5 event is ingested and the deleted
event is marked as deleted (such that the same event is not refetched and resucitated later)"
(nmp:92761); "req-evt-008: when a replaceable event is superseded the superseded one must be
immediately dropped. Auto-cancel." (nmp:92763). Verification, shouted then dictated: "whatever the
fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST --
THAT'S IT" (nmp:83700), "events are fucking validated fucking once via schnorr when their event id
is first seen coming from a relay … events in the db are KNOWN to have the right fucking signature
… when a relay sends us an event for which we alrady have the fucking signature checked via schnorr
we *can* do a string comparison to validate its good; if it's not good we know the relay is evil and
can do something about it … events going out from the database MUST NOT BE FUCKING VALIDATED"
(nmp:83855). And from the app's side, all of it silent: "let NMP deal with relay hints in the
bech32, outbox, cache, replaceable versions coming out of order, deleted events, etc -- we'd just
render whatever is right" (nmp:1337).

**The fix.** Add a short section. Every event is signature-checked exactly once, when its id is
first seen; an app never gets an unverified event and never asks for verification. A kind 5 from
the same author marks its targets deleted permanently — they do not come back on a later fetch. A
superseded replaceable version is dropped at once. Expired events go. Versions arriving out of
order resolve to the right winner without the app noticing.

---

## 11. Coverage rather than completeness, and the atomicity of "accepted"

**Where.** Missing entirely. "Empty is not the same as unknown" covers only live sets.

**What SPEC.md says.** "the app can read what is already known, right now, without waiting" and
"EOSE from a relay means that relay has finished replaying, not that the app is done".

**What he said.** He endorsed an agent's storage contract with "good answer. Yes." (nmp:93288),
including that the store "never reports a global 'synced' / 'syncHealth' verdict", that a relay is
credited for an event only if it actually delivered it, and that accepting a write is atomic:
"'Accept the write + save its receipt + make it visible to queries' must happen as one atomic step.
If saving fails, the app gets no 'accepted' answer at all" (agent's wording, nmp:93264, endorsed at
nmp:93288). Never an authoritative empty — "Treating 'nothing currently cached' as proof that no
event exists" is a defect class (nmp:54260). And the reason a local answer can be trusted without a
completeness claim: "if kinds:[3],authors:[1000-items] returned 500 events and alice's kind:3 was
returned we DO know we received what the coordinate we needed, even if we're prior to EOSE. That's
the whole point of event coordinates"; "ids obviously dont mutate, so if we have that id in the
cache then we're good, the liveqyer/one-off doesn't need to run at all". He also removed two
guarantees on the day the codebase was deleted: "REQ-HIST-002: let's not do any automatic
negentropy, at least not for now; apps that know they need to do a lot of syncing can explicitly
demand negentropy syncing" (nmp:92769) and "REQ-HIST-001: not important; we don't need to concern
ourselves with any guarantee -- if the app wants more backfill they can send queries themselves"
(nmp:92767).

**The fix.** State that fava never claims completeness — no "synced" verdict anywhere — and that
an empty result is never evidence the thing does not exist, generally, not only for live sets. Say
that "accepted" for a publish is atomic with it being durable and visible to queries: if it cannot
be saved, the app is not told it was accepted. Say backfill is the app's to ask for.

---

## 12. Rendering content, resolving `nostr:` references, and lookups that are not relay reads

**Where.** Missing entirely — and not in "Not settled yet" either.

**What SPEC.md says.** Silent.

**What he said.** "content rendering is not so easy -- it's actually insanely complex... and
endless. 'hello nostr:npub1... read my article nostr:naddr1... and buy my nip-99 product
nostr:naddr1.... and also check out this cool kind:1 nostr:nevent1... and this kind:20 photo
nostr:nevent1....' it's insanely hard and I don't want every fucking single app I build to have to
rebuild this every single time and implement renderers for medium-like articles for nip-23 articles,
product viewers for nip-99 and a literal endless amount of renderers for different kinds! You are
handwaving something that is incredibly important" (nmp:658). The library's half: "all we're doing is
telling to NMP 'I need to retrieve whatever is nevent1... or naddr1..., npub1, nprofile1... and let
NMP deal with relay hints in the bech32, outbox, cache, replaceable versions coming out of order,
deleted events, etc -- we'd just render whatever is right" (nmp:1337), with acquisition deduplicated
across occurrences and appearance left to app-owned installable components ("the shadcn concept …
apps shouldn't need to take-it-or-leave it", nmp:732). And a separate acquisition path that is not a
relay read: "does nmp provide a way to consume nip11 docs reactively? … is there a reactive way to
gather tha information such that we won't fire off a bunch of relay nip11 queries all the time (i.e.
caching the result, aggregating multiple livequeries for the nip11 …)" (nmp:11048), corrected by him
immediately — "doesn't 'observe relays' sound like we are going to be watching for nip11 changes?
nip11 is a single http call; not a stream" (nmp:11188).

**The fix.** Add a section: handing fava a piece of content or a bech32 reference turns it into
ordinary demand — hints in the bech32 are used, five mentions of one profile are one fetch, and an
addressable reference updates when its winner changes. Say fava does not render. Add NIP-11 and
NIP-05 as a second acquisition path with its own caching, reactive to read but fetched once, not
watched. If per-kind content formats and inline components are still open, say so there.

---

## 13. Lists — the app-facing shape of editing — and encrypted entries

**Where.** "Changing something that already exists". The section's only example is
`bob.follow(alice)`.

**What SPEC.md says.** Nothing about lists as a surface, and nothing about encryption anywhere in
the document.

**What he said.** "many 1xxxx events allow for using encrypted payloads, for example, keep my list
of muted people in the encrypted content) and, importantly, mixing them (i.e. I might have some
encrypted muted people and some public muted people). Perhaps the API semantic should be
list.reset() (wipe it), list.add(item, encrypted=false), list.remove(item), list.save()"
(nmp:38621), and "existing events can be encrypted using nip04 or nip44 -- I believe both are
supported; we should default to supporting both and upgrading any event we find into nip44"
(nmp:38631), with encryption as a primitive beyond lists: "encrypting event payloads is, on its
own, a recurring primitive that goes beyond 'lists' and should be a reusable primitive (i.e. nip-60
and nip-61 also uses it outside the context of lists)". Also the invented guard he killed: "if
editing an event that has encrypted content and the app says 'add this encrypted tag to it' and the
signer has no encryption support fucking obviously we can reject immediately, if the app says 'add
this tag unecrypted' we dont fucking need to read whats in the content" (nmp:28047), which he called
"completely hallucinated fucking slop" (nmp:28050).

**The fix.** Show a list — add, remove, reset, save — with per-entry visibility, one list holding
both public and encrypted entries at once. Say both NIP-04 and NIP-44 are read and everything is
written as NIP-44. Say that adding a public entry to a list with encrypted content never requires
decrypting it.

---

## 14. Publish outcomes: no answer is a third thing, and there is no cancel after handoff

**Where.** "Sending events".

**What SPEC.md says.** "it learns, per relay, whether it is still trying, or the relay sent OK" —
two states, plus the relay's own words on a false OK.

**What he said.** On the vocabulary — "Authentication denied is not a valid state of relay delivery
outcome (which could just be called PublishingResult); authenticationdenied is about authentication
status, not publishing. What is CancelledBeforeHandoff? Why Ackonledgwd instead of just 'success'?
Retryable also sounds stupid; did it achieve finality on the relay or not? Retryable is not a state,
it's the lack of finality … That number of enums for this sounds insane to me" (fava:48028), and
"Unknown shouldn't be a state." (fava:48068). But silence is real and distinct: "timeout means
'relay outcome unknown,' not 'relay definitely rejected it'" (nmp:35031). What an OK proves: "yes,
if a relay says OK true means that they accepted the event (i.e. they didn't have a newer version of
that same coordinate)" (nmp:24412). And "there's no cancel after it's been sent to the relay,
obviously" (fava:48163).

**The fix.** Three per-relay conditions, not two: not final yet, final and accepted, final and
refused with the relay's own words — and no answer sits in "not final yet", never in "refused". Add
that a publish cannot be cancelled once it has been handed to a relay. There is no aggregate
verdict across relays; per-relay facts are all the app gets.

---

## 15. Many asks becoming one REQ, and dropping one observation not killing another

**Where.** "Asking for events" / "Reactive queries".

**What SPEC.md says.** "Which relays get asked, how many subscriptions that becomes on the wire,
and which of them are still open is fava's business." Nothing about sharing or about dropping.

**What he said.** "what I DO want to keep, what we MUST keep, is if the first subscription hasn't
executed yet (since there's a debounce for it), and the second REQ comes in, they should execute as
one (i.e. a kinds:[1],authors:[1] on relay 1 and another kinds:[1],authors:[1] on relay 1 which both
reach the engine about the same time (I think the debounce is one frame, 16ms?) then they would be
joined and execute as a single subscription, and, of course, if another subscrtipion like
kinds:[1],authors:[1] comes in after any of them has executed already and its open we don't create
another subscription." — while dropping the harder half in the same message: "the 'regroup' concept;
I never asked for that -- I really wouldn't mind completely dropping support for that altogether if
it simplifies things" (fava:45052, approved at fava:45120). From the app side, in a brief he sent: "NMP should reuse running
requests and send only exact missing coverage. Current fallback sends full later query—correct,
but wasteful." (nmp:22263).

**The fix.** State it as an app-visible guarantee: opening the same observation from ten places
costs one subscription, and identical asks arriving in the same frame are joined; an ask that
matches an already-open subscription reuses it. State that dropping one observation never tears
down work another observation still needs. Say explicitly that a subscription is *not* re-grouped
once it is running — he dropped that.

---

## 16. No bound on fan-out, and no gate at the connect door

**Where.** "Routing — where things go".

**What SPEC.md says.** "Their opinions are gathered and used together." Nothing about how many
relays result, and "Naming relays for one call replaces the decision entirely."

**What he said.** "what happens if one of the tagged pubkeysh as 1000 relays in their inbox relay
list? will we try to write to all of them? we shouldn't -> we should select max 2, prioritizing the
relays that we are already connected or that we will have to connect to … we certainly shouldn't
just publish to ALL the relays a 10002 event instructs us to because then we would make NMP apps
very easily DoSed" (nmp:23021), with the gate placed at the connection rather than in the router:
"whatever actually round robins publishing to relays could receive from the 'connect to this relay'
code that executes connections to ANY relay for ANY reason and we gate there and refuse with
'blacklisted relay, won't connect'" (nmp:23021). On hint provenance he first generalised — "if a
relay hint in an event points to ws://localhost we equally need to say 'who pointed us to this
relay? was it the very user via an event they signed? was it a relay explicitly provided (i.e. app
relay, outbox relays), no? then not to immediately be trusted)" (nmp:33678) — then deflated it
himself: "nah, you are over-indexing, this is not a security vulnerability … this is mostly, 'don't
make the user try to publish to ws://localhost because someone left a stupid relay hint or
something'" (nmp:33847), landing on "what if it's by default, we never connect to localhost or
192.168.. etc, unless its app relay or indexer or something like that" (nmp:34091). And the write
destination table he worked out and then complained was collapsed: "Imagine this: I publish an
event, it p-tags 5 pubkeys. So it will be sent to the app-relay (if configured), it will send it to
my own write relay, and it will retrieve the relays of the 5 pubkeys I p-tagged to publish in their
inbox relays, right?" (nmp:22335) / "you kind handwaved away the most important part of what I was
trying to understand" (nmp:22732).

**The fix.** Say a person's list contributes at most a couple of relays, preferring ones already
connected, and why: unbounded fan-out is how an app gets used as a DoS. Say every connection,
whoever asked for it and for whatever reason, passes one gate that can refuse a relay, and that
loopback and private addresses are refused by default unless they were configured as the app relay
or an indexer. Note that this gate also applies to `fava.to([...])`, which currently reads as
absolute.

---

## 17. Where the event comes from — there is no builder story

**Where.** "Anything at all", and "Saying what you mean".

**What SPEC.md says.** `let mut evt = EventBuilder(kind: 1); evt.tags = [["t", "boobs"]];` — raw
field assignment. And "Tags are carried verbatim. Fava neither adds, removes, reorders, nor
validates them."

**What he said.** The builder does work for you: "const newEvent = new EventBuilder(kind: 1)
.content("hello {}", bob) // this makes the bob user get replaced with hello nostr:nprofile1.... and
bob's pubkey to get properly p-tagged .tag(event) // this makes nmp tag the event properly,
including automatically adding relay hints, pubkey hints, etc. .sign(mySigner)" (nmp:93476). The
four overloads, from a brief he sent: `.tag(pubkey)` gives a p tag; `.tag(event)` where "The event
passed in should be the full observed event (with author, kind, tags, etc.) so the builder can
derive all necessary tags automatically" including the NIP-22 e and p tags; `.tag(event, "poop")`
adds a marker; `.tag(["something made up", "value"])` passes a raw tag (fava:32180). And one door:
"we must be dilligently sure that there's one way of doing things; one way of signing, one way of
querying, one way of publishing; all religiously exposed as primitives, flexibility is at the
composite level, but primitives should be carefully designed instead of, for example, having many
different ways of construting an event" (nmp:93466).

**The fix.** Show the builder doing the tagging — replying to an observed event derives its e and p
tags and its relay hints without the app naming them; a pubkey in content is p-tagged. Then narrow
the verbatim rule to what it means: tags the app writes itself are carried through untouched, and
fava adds nothing to an event it was not asked to build. As written, "Fava neither adds…" forbids
the builder he asked for.
