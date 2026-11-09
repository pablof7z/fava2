# fava-live

Values that change while an app holds them, and values derived from them: the `fava-live` crate.
What a subscription returns, and which request fields take a live value, is in
[fava-subscriptions](subscriptions.md). The rule that every owner shows its current state and a change
signal, and that nothing polls, is in [Product](product.md). Protocol crates that return live
values are in [Protocols](protocols.md).

## Requested

> does nmp provide a way to consume nip11 docs reactively?
> …
> is there a reactive way to gather tha information such that we won't fire off a bunch of relay
> nip11 queries all the time (i.e. caching the result, aggregating multiple livequeries for the
> nip11, etc) …

2026-07-13 06:26, Codex session `019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`. Asked of NMP, which fava2
replaces. *Adjacent* (relays): a relay's NIP-11 document is read as a live value, not fetched by
each reader.

> doesn't "observe relays" sound like we are going to be watching for nip11 changes? nip11 is a single
> http call; not a stream

2026-07-13 06:36, Codex session `019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`, in NMP, answering an
agent's "observe relays" wording for the same capability. *Adjacent* (relays): the live NIP-11
value comes from one fetch; it is not a stream of document changes.

> … the reason I ask this is that we made composable queries very much for this kind of case, for
> example a normal approach would be "give me all nip29 groups where I'm a member of" which
> translates to kinds:[39000,39001,39002], "#d": [ < { kinds:[39001], "#p": [$currentPubkey] } > ] …

2026-07-29 11:48, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, in NMP, after an agent
introduced a separate group-discovery demand instead of the ordinary live query. A query whose
input is another query's result and the current pubkey. *Adjacent* (subscriptions, protocols).

> … To illustrate even further. Say I follow 5 people and I'm looking at a feed that's
> LiveQuery(kinds:[30023], authors: [\<LiveQuery(kinds:[3], authors:[$currentPubkey])>])
>
> then, while offline I follow someone new in the app, the local kind:3 adds a 6th pubkey and hence
> the feed of 30023 automatically recomputes and shows me events of all 6 authors.
> …
> (obviously there's nothing SPECIAL about the kind:3, all this functionality must be provided by the
> underlying primitives, the follow/unfollow stuff just inherits it for free).
>
> I'm using "save()" as stand-in, I don't know if that should be publish() or something else; all
> of this is just pseudocode, use your own judgement, don't overfit to my pseudocode.

2026-08-12 09:35, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`, in NMP, in a message mainly
about editing replaceable lists. A feed whose authors come from another live result recomputes when
that result changes. The syntax is pseudocode. *Adjacent* (subscriptions, protocols, publications).

> yeah, I think the output of a live query that gets fed into another reactive query needs more
> richness than just "extra tag x" -- more like a map/reduce style? for example kinds:[3],
> authors:[$currentPubkey] might come (and does come) with broken pubkeys like [ "p", "_@f7z.io" ]
> from broken clients

2026-08-12 15:52, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, in NMP, after an agent
proposed a closed "derive tuples and instantiate demands" operation for nested queries. Idea, not
settled: "map/reduce style" is a question.

> I remember that at one point during design of livequery an agent had asked me if we could use just
> a non-closure way for reducing the output of a query, which I guess we are kind of revisiting now;
> and the reason it gave me was that a closure (if that's what we're doing now) had very terrible
> implications in terms of performance, and in terms of crossing the ffi thing I guess -- I don't
> know -- is that the case?

2026-08-12 16:18, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, in NMP.

> perfect 👍

2026-08-12 16:21, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. An agent answered that the
earlier non-closure decision still held for NMP (typed decoding per tag, structured relation keys,
counted contributors, exact expansion into downstream demand, "without exposing a miniature
programming language"); the user agreed. NMP projected its queries to Swift and Kotlin over FFI;
fava2 has no FFI, and its derivations are closures (A5).

> ok, and this will still work with the approach where the app does something like
> NIO02.following(author: $currentPubkey) so that if the current account switches the list will
> automatically change, right?

2026-08-13 09:52, Codex session `019ffa33-a831-78c3-8d4f-f49ae73ddbfd`, in NMP. A value derived
from the current account follows an account switch. *Adjacent* (accounts, protocols).

> lgtm. how would an app say "show me all bookmarked events by all people who the people I follow
> have muted" (so active pubkey -> follows -> muted -> bookmarked events)

2026-08-13 10:10, Codex session `019ffa33-a831-78c3-8d4f-f49ae73ddbfd`, in NMP, after an agent's
bookmarks design ("lgtm" answers that design; see [Protocols](protocols.md)). The chain is the kind
of composition live values carry: each step derived from the one before.

> what's the .await? at the end of the observe? the idea is that the observe is reactive, right?
>
> use examples that illustrate the reactive nature, for example let's make a feed of "all chat
> messages of all groups the people I follow have in their 1009" -- put that as the first example

2026-08-24 14:48, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, in the first fava. *Adjacent*
(subscriptions).

> use a reactive $current pubkey in your example

2026-08-24 14:54, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`, after the agent admitted it had
invented a DSL and went back to the documented one, whose inputs were reactive sets. An instruction for
that example, not a standing rule.

> … It should just be account and stuff immediately related to it like publishing publishes with the
> right account, queries get automatically recompiled when the account switches if it’s using a
> $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`, sent from Telegram, cutting an
agent's account REPL plan down. *Adjacent* (e2e-apps, accounts).

> So it’s signal based?

2026-09-01 06:11, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, in the first fava,
after an agent replaced a 20 ms sleep loop with a wait on a notify channel.

> Why not per relay?????!

2026-09-01 06:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, after the agent said
the signal was coarse: one for every authentication change, not one per relay.

> fucking of course

2026-09-01 06:13, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9` (arguments of
`/opsx:propose`). An agent proposed a per-relay channel that "can carry the state itself, so you
wake with the answer instead of waking and re-reading"; the user agreed. The later agreement of
2026-09-10 21:09 that signals only say "changed" differs on the payload; the user did not address
the difference. What holds on master is the later one (A2).

> yes, because even thogh I said like a million times that all this shit should just be state
> machines and signals you keep ignoring me and building stupid fucking garbage coupled everywhere

2026-09-01 15:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`, in the first fava,
after an agent reported duplicated connection state and proposed an enum matching the user's connection
state machine. *Adjacent* (product, authentication): state changes reach dependants as signals.

> … * favour signals over cross-domain knowledge …

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, one of the user's "very very
high level preferences for architectural design", for an architect agent's instructions.
*Adjacent* (product).

> strict "nothing should poll", if something polls or would be better if it polls, 99% of the time
> there's a better design to be had

2026-09-03 08:03, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, for an architect
agent's instructions. *Adjacent* (product): a reader waits on a change signal instead of polling.

> … * this is completly missing the reactive queries stuff, which is super complex and long

2026-09-03 08:50, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, reviewing an agent's
draft of a single product specification file for fava2. *Adjacent* (subscriptions, product).

> and if the user follows someone new in a different device how does it autoupdte the 992 query to
> include the newly followed (or unfollowed) pubkey

2026-09-03 11:34, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, after an agent composed a
kind-992 query whose authors come from the current account's kind 3 and said account or follow-list
changes update the same observation.

> … The MVP should be able to satisfy the requirements of ~/Work/mosaico project
>
> * 1 relay
> * nip-29 support
> * multiple keys signing events
> * no nip42 support needed
> * reactive queries …

2026-09-03 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Sent again unchanged on
2026-09-04 07:07. *Adjacent* (product).

> … that's why I'm now insisting in state machines, local state with very clear boundaries and
> ownership and ensuring that things are streams and signals
> …
> when eventX becomes publishable to relay1 then things proceed automatically
> …
> this methodology needs to apply to the whole system

2026-09-04 11:32, Codex session `01a06c15-d2ba-7101-8760-294407e415b6` (`/goal` objective).
*Adjacent* (product): dependants learn of a change through a signal, not by being told what to do.

> … this sounds like it's coupling a specific reactive value (account) inside a subscription -- how is
> that not just another reactive value like the result of a subscription? i.e. how is
> current_account() being reactive not exactly the same "I can change" value as \<kinds:[3],
> authors:[1]> --> both can change, both need its consumer to be able to react to it? …

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`, answering an agent review
that said "A subscription using CurrentAccount must observe Accounts". The current account and a
subscription's result are the same kind of changing value, read the same way.

> … I want the minimal boilerplate possible for an app to be able to do stuff like the following
> (pseudocode!)
>
> fava.subscribe(Query({ kinds:[9999], authors:[ fava_nip02::followed_by([
> fava.session.current_account() ])])
> …
> * shouldn't all queries are reactive queries, shouldn't they be? …

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (subscriptions,
protocols).

> .snapshot() vs .live() is pretty clear

2026-09-06 21:23, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent found `current()`
versus `selected()` too close to tell apart and proposed `current()` for the snapshot and
`watch_current()` for the live reference; the user preferred `.snapshot()` and `.live()`.

> ok, I guess that's good -- so.... now what?

2026-09-06 21:24, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The agent restated that
`snapshot()` reads once and `live()` follows changes, with a follows-driven query built on
`fava.accounts().current().live()`; the user agreed.

> … some relays requiring authentication, queries might be reactive, there are different accounts
> that the app can switch from. Etc.
> …
> The TUI app can allow the user to choose the kind numbers to include in the feed, when the input
> changes, the feed automatically changes just like the current account changing also changes the
> resulting feed, or just how following someone changes the feed automaticaly, etc.

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, describing an API exploration
document; the sketch in it is the user's example of its shape.

> and this DSL still allows for the reactive queries pattern, right? …

2026-09-07 09:48, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, after an agent showed scoped
queries and publishing.

> how are we doing on architectural cleanliness, SRP, clarity on state ownership and transitions,
> signals or other primitives being used to propagate side effects instead of imperatively mutating
> dependant state of unrelated or cross-boundary dependents? …

2026-09-09 07:32, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. *Adjacent* (product).

> remove "changes_since" thats absolutely insanely hrorible! how is that not just a fucking feed that
> gets drained whenever a subscription emits some fucking signal???

2026-09-10 12:07, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, rejecting a
revision-diff API an agent proposed for subscriptions. *Adjacent* (subscriptions): a subscription
signals, and its items are drained.

> with your proposal, we still keep the "reactive queries" feature, though, right?

2026-09-10 20:38, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent had
recommended that subscriptions return only events, that crates such as fava-follows turn events into
their own values in ordinary code, and that request fields accept live sets.

> when you say the proposal can show a mix, why is that? explain more.
>
> also, how would other composed queries work? for example explain how a subscription that shows
> "all events liked by people I follow" -- what would that code look like. when there's a change in,
> for example, one of the people I follow, while I have that subscription open, reacts to a new
> event, what happens, what triggers the update? walk me through the internals of how that would work

2026-09-10 20:45, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent had said a
chain of live values updates one step at a time, and could show a mix if one step read two inputs
from the same source.

> I don't understand what you mean by  Derived values are computed on read, with signals meaning
> "reread".
>
> does that mean that in something like
>
> let follows = fava_follows::follows(&fava, me);             // Live\<BTreeSet\<PublicKey>>
> let reactions = fava.subscribe(Filter::new().kind(Kind::Reaction)).authors(follows);
>
>
> if I follow someone new the subscription for reactions does not get resubscribed automatically?

2026-09-10 21:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent answered
that it does resubscribe, and that a signal is a doorbell: whoever hears it reads the current value,
so a step with two inputs from one source (follows minus mutes) never reads Bob's follows with
Alice's mutes.

> that sounds good, /opsx:propose

2026-09-10 21:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent asked the user to
confirm three things: signals only say "changed" and values are read fresh; a changed request gets a
fresh route and REQs it no longer needs are closed; publish fixes `created_at`. The user agreed to
all three. The first is this area's; the second is [fava-subscriptions](subscriptions.md)'s, the third
[fava-publications](publications.md)'s.

> explain to me why we need this `live` thing, the `fava-live` crate, and stuff related to it; I
> don't quite get why its needed -- I understand its related to the fact that we want to support
> reactive queries and shit like that, but I still don't understand how it works, why its needed, why
> we also have these snapshot() things, this .next().await things... etc

2026-09-15 09:40, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> but if everything needs it, why does everything need to explicitly name it? that's what I guess I'm
> asking about, it just all looks so boilerplaty

2026-09-15 09:43, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, after the agent explained
`Value`, `snapshot()`, a change wake that carries no value, derived values, fixed values, and why a
subscription has both a state (`live().snapshot()`) and an item stream (`next()`).

> but is there a cost in not making it optional and just having a Live\<Scope> that never actually
> changes? or a filter that never actually changes?
>
> like, what's the downside of making it omnipresent?

2026-09-15 09:47, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. The agent had answered that
Rust has no ambient reactive runtime, so the input that moves is named in the types, and that a
plain value is accepted where a live one is expected.

> but couldn't what's reactive be inferred? for example if I do fava.subscribe({ kinds:[1] }) then we
> know that filter is not reactive, if I do fava.subscribe({ authors: [
> fava.session().currentPubkey() ] }) then we know that that filter is reacrtive.
>
> and some stuff is always reactive, right? like `let sub = fava.subscribe` always tells me whether it
> eosed or not so what's the point of having `sub.live().snapshot()` and all that shit? can't it do
> like sub.eosed.await or some shit like that?
>
> again, I literally know NOTHING about how all this shit works, I'm just poiting at things that look
> odd to me, not that you should agree

2026-09-15 09:52, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Idea, not settled. The agent
answered that the type already carries the inference (the producer names a value live once) and
offered `eosed()`/`relays()` accessors as derived views.

> and this  sub.eosed().changed().await thing is signal based thing? it just looks so insanely
> boilerplaty, I mean, coming from svelte and shit like that.... is this how normal rust libraries do
> reactivity?

2026-09-15 09:55, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> no, we can keep the combinators thing out

2026-09-15 09:57, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. The agent had said fava-live
is a composable `tokio::sync::watch`, that the Svelte feel belongs to the app, and offered
combinators as a follow-up: `wait_until(..)`, `wait_true()`, `stream()`, and the
`eosed()`/`relays()` accessors. The user declined them.

> can't the scope have a live list of relays instead?

2026-09-17 11:21, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, after an agent's review found
that a scoped-defaults design dropped the live relay sets fava-simple-groups used. Idea; changed by
the entries of 15:01 and 15:06 below. *Adjacent* (scope).

> What if, what if the entire Fava handle itself is live? Like, for example, when there's a change,
> couldn't it reconcile what has changed? I have no idea. Maybe it's a stupid idea.

2026-09-17 11:40, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Idea, not settled; changed by
the entries of 15:01 and 15:06 below.

> Simple groups crate would have to listen for changes on the list, on the on the handler or
> whatever. Couldn't just fava handle do that, and that's it?

2026-09-17 11:41, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Idea, said of live relays;
changed by the entries of 15:01 and 15:06 below: simple groups does not follow relay changes.

> … NO!
>
> No exceptions; this is simpler, stop trying to be so fucking clever! if a thing is still running,
> it reacts to changes in the live relays, if its not live, it doesnt; stop trying to be so clever
> and adding exceptions to things

2026-09-17 14:44, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, rejecting an agent's timing
rule for live relays (long-lived subscriptions follow changes; finite query and publish
sample the set when admitted; a stored publication cannot store the live value). Said of live
relays, which the next two entries remove.

> ok, this is not fucking worth it; let's remove capability of live changing relays and simple groups
> should just not support that either

2026-09-17 15:01, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`, after the agent asked the user to
approve a rule for undoing an applied exclusive relay set. This changes the 11:21 idea: relay sets
are not live.

> I want the simple version; whatever is the simplest, no live relays can be specified, do you
> fucking understand?

2026-09-17 15:06, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. This holds now: no live relay
set can be given. *Adjacent* (scope, protocols).

> cant we just have like different tokio channels for whatever of this bullshit is needed? like for example if the app wants to render a list of relays that an event was published to as they are published there it could just "connect" to that broadcast of that publication if it wants to receive an event-driven notification? I have no idea if this makes any sense at all or is rust idiomatic, I'm just pointing at the fact that how this is designed is completely up for grabs and should be as simple as possible; all complexity should be justified

2026-10-01 08:47, Codex session `01a0f28b-b64c-79b0-99bd-da5d5317a8bd`.
Illustrative channel suggestion during publishing-flow simplification. It selects no channel
primitive, payload, public method or replacement of readable current values.

### Observation output is incremental

> "That copying follows from complete, immutable, flat snapshots after every change" => I never asked for this fucking requirement! Who the fuck said that I wanted that?? Why all this hard stuff? why don't we we just tell the consumer "yo, this new event arrived", "yo, this event id x is deleted, remove it", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things

2026-10-22, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. [fava-observations](observations.md#incremental-event-delivery) records approval of
the incremental delivery plan. It does not change fava-live's state-value contract.

> do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes so basically I would log in, a subscription starts and remains open pulling the kind:3 of that pubkey and mapping it to the p tags basically so sub2 is a kinds:[1] and authors has all the pubkeys tagged in the kind:3 retrieved

> this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!

2026-11-03, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is unavailable. The first message asks for a
subscription whose filter field is another subscription's mapped, live result; the second puts the
mechanism at the primitive level, with `fava-follows` as a DSL over it. *Adjacent*: a nested query's result is an ordinary live set ([fava](fava.md) A31).

### Excessive CPU while observing a composed group query

> 71792  fava-repl    299.7
>
> it's killing my ocmputer

2026-11-09 19:34 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`.
The report concerns the running followed-group showcase. The owning traversal correction
preserves the existing state-value and wake-only contract.

## Assumptions

- A15. **Shared dependency traversal (2026-11-09, reviewed implementation design).**
  Each derived node keeps a private flattened dependency description. Shared producer leaves
  are deduplicated by identity before stamp collection or change waiting, so a diamond-shaped
  dependency graph is traversed as shared dependencies rather than expanded into repeated
  paths. Dynamic `all()` nodes have stable descriptor identities and refresh descriptions of
  their current children when membership changes.

  Stamp collection reads unique producer revisions directly. The existing before/after
  validation retries when an input moves; computation remains lazy and memoized (A3/A4).
  Original `Input`s remain held for their native retention and lifetime (A7). Fresh cursors
  start caught up; clones of existing `Changes` preserve their pending cursor position.
  Dynamic membership retargets the cursor's current dependency leaves. Dependency descriptions
  belong to their native graph; existing signal and closure semantics remain unchanged.

  The live graph owns dynamic dependency descriptions. `Changes` keeps weak references to
  those descriptions and retains wake state, rather than their captured live values or native
  operation holders. A private descriptor-drop wake lets a waiting cursor remove a disappeared
  dynamic branch; surviving branches remain observable. That wake describes observation
  metadata and is excluded from producer-liveness calculation. Cleanup alone does not return
  a public changed notification: the cursor refreshes its dependencies and continues waiting
  for surviving producer signals, or returns `Closed` when none remain. Actual producer closure
  and pending source wakes keep their existing semantics (A8). Keeping a cursor after the final
  dynamic view is released does not keep its native operation alive.

- A1. The producer is `Value<T>`, the view is `Live<T>`, and the wake-only cursor is `Changes`.
  `snapshot()` and `live()` are the user's choice (2026-09-06, said of the current account);
  `Value`, `Changes`, `changed()`, `changes()`, `Capture`, `Notification`, `Input` and `Closed` are
  agent names.
- A2. A wake carries no value and means "this may have changed, read again". The user agreed that
  signals only say "changed" (2026-09-10); a wake on every `set`, even of an equal value, and a
  derived view waking whenever any input wakes, are agent choices. This differs from the
  2026-09-01 agreement to a per-relay signal that carries the state.
- A3. A derived value is computed when read and reused until an input changes; unread, it does no
  work. The agent explained this before the user agreed that values are read fresh (2026-09-10);
  the mechanism is the agent's.
- A4. A read never mixes old and new inputs: after computing, it checks that no source moved and
  computes again if one did. The follows-minus-mutes example is the agent's.
- A5. Derivations are ordinary Rust closures (`map`, `derived`, and `SubscribeBuilder::flat_map` in
  [fava-subscriptions](subscriptions.md)). In NMP the user agreed to reduce query output without
  closures, for performance and FFI reasons (2026-08-12); fava2 has no FFI, and the user has not
  spoken about closures for fava2 derivations (the user's fava2 messages mention "closure" only in pasted
  agent text and in "don't mandate a closure" for relay authentication, 2026-09-03).
- A6. The derived operations are exactly `map`, `zip`, `all`, `fixed` (also `From<T>`) and the
  general `derived`, plus `ptr_eq` to tell two handles of one view apart from equal values. The set
  is the agent's; the user asked for "map/reduce style" richness in NMP (2026-08-12).
- A7. Holding a derived value holds its inputs and whatever they hold.
- A8. `Value::close`, or dropping every clone of a `Value`, closes it. Views keep the last value
  and `changed()` returns `Closed`; a derived view is closed once all its inputs are; a fixed value
  reads as closed.
- A9. Every value carries a revision, and `capture()` captures value, revision and closure together.
  `Value::set_notify_later` installs a value without waking and returns a `Notification`, so an owner can
  finish its own transition before readers wake; no lock is held while wakers run.
- A10. Live is opt-in at the input: `Live::fixed` or `From<T>` puts a plain value where a live one
  is expected, and whoever produces a changing value names it live once. This is the agent's answer
  to the user's questions of 2026-09-15 (why name it, why not everywhere, why not infer it); the
  user's next messages (09:55, 09:57) neither accepted nor rejected it.
- A11. Wakes use `tokio::sync::watch`; several changes before a read give one wake, and a reader
  sees the latest value only. Observation event changes use the creation-time callback owned by
  [fava-observations](observations.md), rather than a fava-live state value.
- A12. `Live` has no helper that waits for a value to satisfy a condition, and no other
  combinator (`wait_until`, `wait_true`, `stream`, `eosed()`/`relays()` accessors): the user kept
  them out (2026-09-15 09:57); an app waits with `changed()` and `snapshot()`. The pad's pending
  item "live-wait-for" asks for such a helper; an agent wrote it, no words of the user's back it, and
  reopening it needs the user's say.
- A13. Each view has its own wake cursor. A new view, a clone and a `Changes` cursor start at the
  current value and do not wake for changes made before they existed.
- A14. Publication observation must justify its representations and notification steps against
  the 2026-10-01 simplicity ruling. Open: whether its existing custom handle should use these
  existing live primitives directly. Separate Tokio broadcasts are not an accepted additional
  observation path; neither existing machinery nor a new channel earns authority merely by
  being available.

## Design

`fava-live` holds one current immutable value per producer and lets any number of readers observe
it. The owners listed at the end show changing state as a `Live<T>`, and a value derived from
other live values is itself a `Live<T>`, so the current account, relay demand progress and a
protocol crate's follow set are read the same way.

### Values and views

A `Value<T>` is the producer. `Value::new(initial)` creates it; `set(value)` installs a new value
and wakes every view, and fails with `Closed` once closed; `set_notify_later(value)` installs it and returns
a `Notification` whose `notify()` wakes the views later (A9). `snapshot()`, `revision()`, `capture()`
and `is_closed()` read it; clones share the one value.

A `Live<T>` is a view. `snapshot()` returns the current value as an `Arc<T>` without consuming a
wake; `capture()` returns a `Capture` with the value, its revision and whether the producer has closed,
all from one instant; `revision()` and `is_closed()` read those parts. `Value::live()` attaches a
view at the current value (A1).

### Change signals

A wake carries nothing: it says the value may have changed, and the reader reads again (A2). Each
view has its own cursor: `live.changed().await` waits for that view's next wake, and
`live.changes()` returns a separate `Changes` cursor that starts at the current value and reads
nothing. A new view or a clone starts at the current value, so it does not wake for earlier
changes. Cloning an existing `Changes` cursor preserves its position, including a pending wake;
each cursor can then consume that wake independently. Several changes before a read give one
wake (A11). `changed()` returns `Err(Closed)` once
no further wake can come. The crate adds no waiting combinators, accessors or streams on top of
`snapshot()` and `changed()`: the user kept them out (A12).

### Derived values

- `live.map(f)` is `f` applied to the value.
- `left.zip(&right)` is the pair of both values.
- `list.all()` turns a `Live<Vec<Live<T>>>` into a `Live<Vec<Arc<T>>>` of their current values. It
  wakes when the list changes and when any listed view changes, following the views the list holds
  now.
- `Live::fixed(value)`, also `Live::from(value)`, never changes; it goes where a live value is
  expected (A10).
- `Live::derived(inputs, compute)` is the general form: `compute` reads only the given `Input`s.
- `live.ptr_eq(&other)` reports whether two handles are the same view; `false` says nothing about
  their values (A6).

A derived value runs its function when read and keeps the result until an input's revision moves;
nobody reading means no work (A3). After computing, a read checks that no input moved meanwhile and
computes again if one did, so a read of follows minus mutes during an account switch gives
Alice's follows minus Alice's mutes or Bob's minus Bob's, never a mix (A4). A derived view wakes
whenever an input wakes. Functions are closures (A5).

Shared dependencies use the node's cached flattened description (A15). A stamp or wait visits
each distinct producer leaf once in that traversal; repeated paths to the same producer do not
repeat its work. Dynamic `all()` membership refreshes the current child descriptions while
keeping source revision validation and cursor positions intact. The original inputs retain
what they own independently of these traversal descriptions.

### Lifetime

A derived value holds its inputs, and what they hold, until it is dropped (A7). `Value::close`,
or dropping the last `Value` clone, closes a producer; views keep the last value, and a derived view
closes when all its inputs have (A8).

### Where live values appear

- [fava-subscriptions](subscriptions.md): relay demand progress is readable live state.
  [fava-observations](observations.md) accepts live filters; event changes use its callback.
- [fava](fava.md): `Fava::defaults()` exposes the default scope, including the default signer, as a `Live<ResolvedScope>`; signing returns a future.
- [fava-relay and fava-relay-pools](relays.md): `Relay::connection()`, `Relay::nip11()` and `Req::progress()`.
- [fava-routing](routing.md): `Route::live()`.
- [fava](fava.md): a `LiveQuery` goes into a filter field, and `LiveQuery::start()` gives its
  result as a live set (`ValueSubscription::live()`).
- [Protocols](protocols.md): `fava_follows::follows` takes a live set of authors and returns a
  `LiveQuery`; `fava_simple_groups::saved_by` takes a live set of authors and returns a live set;
  `fava_simple_groups::state_of` returns a live value.
- [fava-scope](scope.md) takes plain relay sets: no live relay set can be given.
