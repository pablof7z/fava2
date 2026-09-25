# Resolution review: relays

Master `40187b4`. Every master claim below was checked with `git -C … grep … master` or
`git show master:<path>` in this review; line numbers are master's. The spec is
`docs/specs/relays.md` (A-numbers are its assumptions).

### relays A29: EOSE is a state or a flag

Today: `ReqState` is `WaitingRelay | Asked | Eosed | Closed(String)`
(`crates/fava-relay/src/relay.rs:39-55`); `reader_state` derives `Eosed` as a state
(`relay.rs:162-175`). `fava-subscriptions` folds it into `RelayStatus` with the same four values
(`crates/fava-subscriptions/src/lib.rs:343-353`, fold at `:2276-2303`) and also carries
`RelayReply::eose: bool`, documented "Compatibility projection of `status == RelayStatus::Eosed`"
(`:365-366`).

His words:

> the relay is either connected or not, if it's not connected then any req that lands there is on pending, and when the relay connects it's sent to the relay, there is no "connecting" state for REQ, there is no "writing" state for REQ, we either called relay.req() or we fucking didnt! if we did, that's it! that's fucking enough. it can go into maybe some "limited" or "restricted", whatever the fuck nip-01 says about relays closing a REQ.  "Ended(why)", fucking retarded, is it active (as in, we sent the REQ), we do want to know "did it send EOSE?" but that's not a state, that's a flag on the query.

2026-09-10 18:52, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Said of `RelayReadPhase`, the relay REQ state that became `ReqState`.

> most of the time just saying "this query resulted has EOSEd in these relays, and we're still trying to connect to relay x, y and z and relay a, b and c rejected the REQ with ...." is more than enough.

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The same message sketches `{ 'relay1': { eosed: true, … } }`: a flag.

> I should be able to do stuff like sub.relays[0].status (eosed) or sub.relays[0].filter (to see what was the filter that executed in that relay like kinds:[0], authors:[alice]), or be able to have a way to show if sub.relays[0].eosed === true

2026-09-14 19:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Subscription level, "DIRECTIONALLLY"; offers the flag form again.

> can't it do like sub.eosed.await or some shit like that?

2026-09-15 09:52, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

Verdict: SETTLED. The only direct ruling on the relay REQ's state (09-10 18:52) says flag; every
later form he wrote (`eosed: true`, `eosed === true`, `sub.eosed`) is a flag, and "status
(eosed)" is prose in a sketch he called directional. The writer's "later words give both forms, so
they do not decide it" misreads a directional sketch as a counter-ruling.

Work: code. `ReqState` becomes the REQ's phase with his words (pending, active, closed with the
relay's message) plus an `eosed` flag, e.g. `Live<ReqStatus { phase: Pending | Active |
Closed(String), eosed: bool }>`; `eosed` still resets on a new connection (A11's behavior, agent
call). Files: `fava-relay/src/relay.rs` (`ReqState`, `reader_state`, `recompute`), `README.md`;
`fava-subscriptions` (`RelayStatus`, `relay_status`, `RelayReply`: the `eose` "compatibility
projection" becomes the real flag and the `Eosed` status value goes, removing that duplicate);
`crates/fava/src/lib.rs:2258-2270`, `crates/fava/tests/autonomous_relay.rs:135-137`,
`examples/crates/event-samples/src/lib.rs:498-500`,
`examples/e2e/relay-query-routing-explorer/src/main.rs:263`. Size M; risk low (state derivation is
unchanged, only its shape). Depends on nothing; do together with the naming item below; overlaps
the subscriptions reviewer's `RelayReply::eose` item (same change should resolve both). Plain
change, no OpenSpec needed.

### relays A11: the `WaitingRelay` name

Today: `ReqState::WaitingRelay` (`relay.rs:44`), `RelayStatus::WaitingRelay`
(`fava-subscriptions/src/lib.rs:346`), rendered "waiting-relay" in the explorer app
(`examples/e2e/relay-query-routing-explorer/src/main.rs:263`). `Asked` is the other agent name.

His words:

> "waiting"?
>
> so these relay.req() will... wait? wait for what? this shit doesn't need to wait for fucking anything

2026-09-10 20:21, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Reacting to "waiting" in an agent's description of the REQ.

His own words for the same two facts are in the 09-10 18:52 quote above: "any req that lands
there is on pending" and "is it active (as in, we sent the REQ)".

Verdict: SETTLED. He rejected "waiting" for a REQ and named the two phases himself: pending and
active.

Work: code (rename), done in the same change as A29: `WaitingRelay` → `Pending`, `Asked` →
`Active`, everywhere listed in A29. Size S inside A29's M. Names still go through his Symbol Gate
review.

### relays A8 / A31: a broader open filter covers a narrower new one

Today: `covers` (`relay.rs:649-674`) returns a cover only when the two filters are equal or
differ in exactly one set field (`without(open, field) == without(new, field)`, `:657`).
`kinds:[1]` open does not cover `kinds:[1], authors:[a]` (for `Authors`, `open.authors` is
`None`, so `common_values` gives `None`, `:623-629`), and `kinds:[0,1], authors:[a,b]` open does
not cover `kinds:[1], authors:[a]` (two fields differ). Different `since`/`until`, or any
`limit` on unequal filters, covers nothing (`:653-655`; tests `:2188-2201`).

His words:

> collapsing queries needs to happen:
>
> 1. at the relay level (that's where aggregation happens)
> 2. it must check for "does a filter that is = or a superset of this other filter already exist or is scheduled to exist"?

2026-08-17 20:27, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`.

> If query kinds 0 authors [1, 2] has been ran then kinds 0 authors [1] should match

2026-08-24 05:41, Pi session `01a03078-d129-7825-a2d9-4cfe4666ef31`. Said of reusing a completed query; the same containment rule.

> If relay1 already has ids a,b subscribed and a new subscription comes for ids b,c the b,c - a,b = [c] because the subscription as it will execute in the relay is not empty (ie it’s not already covered) it executes as [c] and refcount++ the a,b subscription

2026-09-14 12:17, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. Partial coverage: send only the difference.

> if a filter has since/until that doesn't precisely match the other filter we're comparing against, we determine that's not a match? is that not the case?

2026-08-15 11:07, Pi session `01a004d2-23ed-71c4-899e-fe38cde3653f`. His own boundary on time windows (NMP).

> the only exception I could imagine is if the pre-EOSE subscription returned exactly the limit of events the relay announces as its default_limit in the nip11?

2026-08-15 09:55, Pi session `01a004d2-23ed-71c4-899e-fe38cde3653f`. He himself names a limit as the case where a covering subscription may have left events out.

Verdict: SETTLED. "= or a superset" is firm; master implements only the one-field case.

Work: code. Generalize `covers` to containment: an open filter covers the new one fully when, for
every set field the open filter constrains (`ids`, `authors`, `kinds`, each single-letter tag), the
new filter constrains it with a subset, `since`/`until` are equal (his 08-15 11:07 rule), and the
open filter has no `limit` (equal filters with the same `limit` still cover, as today). Partial
cover stays his "b,c - a,b = [c]": when the open filter contains the new one on every field but
one and overlaps on that one, subtract the overlap there. The one-field rule becomes the special
case, so `absorb` (pending merge, `:703-755`) is untouched. Files: `relay.rs` `covers`/`subtract`
and `cover_tests`; spec A8/A31. Size S-M; risk medium (a wrong cover under-fetches, so it needs
the containment cases as unit tests). Nothing depends on it. Plain change.

### relays A4 / A30: give up on a relay that keeps failing

Today: while anything holds a relay, `run_conn` redials forever: `100 ms << failures.min(6)`,
capped at 5 s (`relay.rs:1977-1979`); nothing counts toward giving up (search
`give.?up|gave.?up|unreachable` in `crates/fava-relay/src` hits only the count-timeout comment at
`relay.rs:1485` and test strings; the backoff line above is the control hit). A held send is
rewritten after every reconnect and reply timeout until `OK` (`relay.rs:1288-1294`, `:1486-1505`).

His words:

> A relay that keeps failing eventually gets given up on: yes, give up after a while
> Don't hammer relays the instant the app reopens: yes, obviously

2026-08-18 21:01, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Each line before the colon is an agent's design line (NMP publishing store); after it, his answer.

> even things that are seemingly temporary like a relay offline or a rate-limit shouldn't be attempted forver!

2026-07-29 13:37, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Said of publishing retries.

> 1. yeah, I don't need so much visibility into backing off, I don't care, whatever is easiest

2026-08-17 17:11, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> * How long does that authorization last?
>
> when there are no more requests with a demand on the resource being demanded

2026-09-09 12:30, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. fava2's demand model: a connection lasts while something demands it.

> => that would mean it's still unsent, pending, or whatever is the prior state.

2026-09-10 17:53, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering "An unconfirmed send still ends as Stopped": a send the relay never answered is not ended by fava.

> most of the time just saying "this query resulted has EOSEd in these relays, and we're still trying to connect to relay x, y and z and relay a, b and c rejected the REQ with ...." is more than enough.

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. For reads, "still trying to connect" is the reported fact he expects.

Verdict: RULE-DECIDED for the relay; the give-up itself belongs to the holder and is OPEN in
Publications. His fava2 rules put the decision with the demand: a relay connects while something
holds it (09-09 12:30), and an unanswered send is not ended by fava (09-10 17:53). So "given up"
cannot be the relay closing on its holders; it is a holder dropping its demand. For reads the
holder is the app's subscription, whose "still trying to connect to relay x" is what he asked to
see (09-07 08:34). For sends the holder is a publication destination: when it gives up and what the
publication then shows is Publications A12's open question, not the relay's. What the relay alone
owes his words is not hammering: a 5 s cap redials a dead relay about 17,000 times a day.

Work: code, S. Raise the reconnect backoff cap in `run_conn` (`relay.rs:1977-1979`) from 5 s to
minutes (agent picks the number; he said "whatever is easiest"). Spec A4/A30: say the relay never
gives up while held and point "given up after a while" at Publications A12. Hand-off to the
publications reviewer: their question should be "after how long does a destination that never
answered count as not delivered, and what does the publication show?" Risk low (only a slower
redial of a relay that came back). Plain change.

### relays A34: a relay's networking and its query execution in distinct modules

Today: `crates/fava-relay/src/lib.rs:9-12` has four modules: `context`, `relay`, `transport`,
`wire`. `relay.rs` (2,221 lines) holds the connection loop and backoff (`run_conn` `:1943`,
`run_session` `:1999`, `ready` `:1246`, `disconnect` `:1366`), REQ sharing and coverage (`Field`,
`covers`, `subtract`, `absorb` `:558-755`, `add_reader` `:913`, `detach` `:1017`), AUTH
(`authenticate` `:799`, `auth_wanted` `:1527`, `auth_result` `:1564`), sends and counts, and the
NIP-11 fetch (`fetch_document` `:859`).

His words:

> for NDK I had to break responsibilities of relay's networking and relay's query execution into very distinct modules -- I would expect the same to hold here: how to aggregate subscriptions at the relay level, how to execute them, state of active subscriptions, etc, is a very different concern to networking with the relay

2026-08-19 09:22, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. NMP.

> shouldn't we decouple fava-relay (connection, subscription tracking and mgmt) and fava-relay-pools where demands/queries for relay connections can be placed?

2026-09-09 21:09, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. Puts connection and subscription tracking in the same crate, `fava-relay`: the split he expects is modules, not crates.

Verdict: SETTLED. He stated the expectation and later placed both concerns in one crate, so the
work is a module split inside `fava-relay` and no new boundary question arises.

Work: code (move only). Split `relay.rs` into modules by concern: connection (the `run_conn` /
`run_session` actor, backoff, `ready`/`disconnect`), REQ sharing (`covers`/`subtract`/`absorb`,
readers, `reader_state`, pipelines), AUTH, sends/counts, NIP-11 document. Size M; risk low (no
behavior change); best done after the superset-coverage and flag changes, which edit the sharing
code, so they do not conflict. Plain change. Spec A1/A34 then drop the "one module" sentence.

### relays A17: `DocumentResult::Present`

Today: `pub enum DocumentResult { Present(JsonValue), Missing }` in the transport contract
(`crates/fava-relay/src/transport.rs:33-37`, `Transport::document` `:54`), matched in
`relay.rs:871-881`, produced by `fava-transport-websocket/src/lib.rs:221,239`, the channel
transport (`transport.rs:122,131,235`) and tests (`fava-simple-groups/tests/package.rs:95-96`,
`fava-relay-pools/src/lib.rs:128`, `crates/fava/tests/multiplexing.rs:477`).

His words:

> "Present" imagine calling it "present" ffs! Maybe "loading", maybe "error", but "present", just fucking show the document if it's fucking there, jesus christ

2026-09-10 18:52, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Said of the relay document state then built.

Verdict: SETTLED. Same word, same place, and his "just show the document if it's there" says
what replaces it.

Work: code, S. Delete `DocumentResult`; `Transport::document` returns
`BoxFuture<Result<Option<JsonValue>, TransportError>>` (`None` = the relay serves no document).
Update the call sites listed above and the channel transport's `DocumentRequest::complete`. Risk
low. Plain change.

### relays A32 / pad `relay-subscription-limit`: what a relay does at its subscription cap

Today: nothing reads NIP-11 `limitation.max_subscriptions` (search `max_subscriptions|limitation`
in `crates` is empty; the pattern hits `examples/crates/e2e-support/live/run-supervised.py:275`,
a relay fixture config). A relay at its cap answers `CLOSED` → the REQ becomes terminal
`Closed(message)` (`relay.rs:1757-1774`, `:1089-1112`), or `NOTICE` → the REQ stays `Asked`
forever and the text reaches only `Relay::notices()` (`relay.rs:1716-1720`).

His words:

> I don’t want REQ merging after they’ve been executed!!!! They only get into a single REQ when they are accumulating before they get executed (a few millisecond debounce) I think this is the 5th I say this. Why does this fucking shit keep coming up??! Once a subscription fucking executed IT IS NOT DUCKING REPLACED!!!! MAN YOU LOVE ADDING COMPLEXITY FOR NO REASON!!!!

2026-09-14 12:03, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> or "oh, relay1 it's at capacity, no new subscriptions can be created there so I wont even consider that one"

2026-09-10 11:10, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. A router-side idea he then parked:

> ranking relays, something for the future, to keep track of, not to do now at all, just something to consider so our design doesn't completely shut off that possibility

2026-09-10 11:26, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: OPEN, narrowed. The pad's option B (send the whole filter as one REQ and close older
ones) is SETTLED out: it replaces sent REQs. What remains is A (hold new REQs until one closes)
versus today (send anyway and report what the relay says). Nothing he said picks between them.

Question: Some relays accept only 20 open REQs at once and say so in their NIP-11 document. When
fava already has 20 open on such a relay and needs a 21st, should the 21st wait until one of the
20 closes, or be sent anyway, so the relay refuses it and the app sees the relay's refusal message?

```text
relay.example: NIP-11 says max_subscriptions = 20; 20 REQs open
app opens feed #21
  wait:   REQ #21 shows Pending; written when any of the 20 closes
  today:  REQ #21 sent; relay answers CLOSED "error: too many subscriptions"; it shows Closed(...)
```

Recommendation: wait. It is the only option that keeps apps working on common relays (primal,
nos.lol cap at 20) without replacing a sent REQ; cost: the relay reads the cap from its NIP-11
document (fetched on connect) and holds REQs past it in the pending set it already has.

### relays A35: who holds connection demand, the pool or each relay

Today: `RelayPool` keeps only `(URL, required account) → Relay` membership and shutdown
(`crates/fava-relay-pools/src/lib.rs:10-96`); each `Relay` counts its holders (`Demand`,
`relay.rs:245-267`) and connects/disconnects itself (`run_conn` `:1950-1963`, `needed`
`:1228-1236`).

His words:

> It's up to the relay pool code to decide "we need to connect", "we need to disconnect"

2026-09-09 12:30, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. In the same message:

> I'm speaking in very course, directionally correct ways, what I'm saying is not to be taken literally, it's just how very very high level it should work.

2026-09-09 12:30, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

> did I already said many times there should be a fucking fava-relay-pools that receives fucking demands for connectivity and handles all that fucking shit???

2026-09-10 20:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering an agent that had no pool crate at all.

> other than that I agree with the each relay (fava-relay) is in charge of managing its demands, and all that.

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. The plan he agreed to lists "each relay: demands, shared REQs, replies, EOSE, closure".

> why would nip-11 be something relaypool owns? its obviously something about an individual relay, not a relaypool

2026-09-15 14:40, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`.

Verdict: SETTLED. The 09-09 placement is one he marked as directional; the 09-10 anger was at
the missing pool crate, which now exists; his latest word (09-15 11:27) gives each relay its
demands. Counting demand in the pool too would give one fact two owners. Master matches.

Work: spec only, S. Drop "Open" from A35 and the hedge in A1; cite 09-15 11:27. The pool stays the
place a relay (and so a demand) is obtained; cross-relay policies he floated (ranking, blocklist
gate) stay parked.

### relays pad `req-resume-since`: add `since` when REQs are rewritten after a reconnect

Today: on a new connection every sent relay subscription is rewritten with its own filters
(`relay.rs:1270-1277`); `since` appears in `relay.rs` only in a comment (`:1570`) and the coverage
tests (`:2188-2191`); the `filters: subscription.filters.clone()` control pattern hits `:1275` and
`:1903`.

His words:

> Once a subscription fucking executed IT IS NOT DUCKING REPLACED!!!!

2026-09-14 12:03, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> * any type of complexity must be clearly stated and guarded and extremely earned

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

Verdict: RULE-DECIDED: do not build. He never asked for it (corpus search `since[ =:]|resume|
reconnect` finds no request for it); it is a bandwidth optimization with no correctness gap
(rewriting the full filter re-covers any gap and the store drops duplicates); it rewrites a sent
REQ's filters and breaks A8's equal-`since` coverage rule; AGENTS.md: "Build the smallest coherent
product ... Do not expand scope speculatively."

Work: none in code; delete the pad item.

### relays pad `relay-state-without-demand`: read connection and NIP-11 without holding a connection

Today: done. `Relay` "creates no connection demand" (`relay.rs:238-243`); `connected()` and
`nip11()` hold nothing (`:399-402`, `:463-468`); the pool has no `connected(url)`/`nip11(url)`
(search `fn (connected|nip11)` over `fava-relay-pools` and `relay.rs` hits only `relay.rs:400,466`);
`fava-simple-groups` reads `relay.nip11()` directly (`crates/fava-simple-groups/src/lib.rs:293-303`)
and polls nothing (search `sleep|interval|from_millis` in its `src` is empty; the same pattern hits
the two apps below). The residue is in two e2e apps that poll `connected()` every 25 ms:
`examples/e2e/simple-groups/main.rs:314` and `examples/e2e/reactive-feed/main.rs:415`.

His words:

> removal of ANY polling, ANY arbitrary limitation, relay connectivity as state machines should be the model to follow in everything that makes sense to apply

2026-09-02 22:14, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`.

Verdict: NOT-A-THING for the library (the pad item is stale). The two app polls are RULE-DECIDED:
hold `relay.connected()` and await its change (`Live::changed`, as `crates/fava/src/lib.rs:2263`
does) instead of sleeping.

Work: pad delete; e2e fix S, belongs to the e2e-apps reviewer (overlaps pad item 14
`live-wait-for`).

### relays pad `http-requests`: NIP-11 over a fava2 HTTP interface

Today: NIP-11 is fetched by the transport (`Transport::document`, `transport.rs:54`), implemented
with `reqwest` in `fava-transport-websocket/src/lib.rs:193-241`. No HTTP crate or trait exists
(search `fava-http|trait Http` over `Cargo.toml` and `crates` is empty; `Cargo.toml:15` lists the
other crates). The pad says "Decided: fava2 owns HTTP, `trait Http` + reqwest adapter, NIP-11
moves onto it"; the spec no longer carries the old A33.

His words: none on an HTTP interface. Searched `http request|http client|reqwest|fava-http|trait
Http|HTTP|nip-?05|blossom|fetch` over both corpora: the only hits of his are "nip11 is a single
http call; not a stream" and pasted agent text. The rules that decide it:

> we should lean towards not violating YAGNI rather than too early acceptance of adapters and complex abstractions "just in case".

2026-08-13 20:33, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`.

> don't you think tha a new architectural boundary should require EXPLICIT checking with me?

2026-08-29 17:51, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`.

Verdict: RULE-DECIDED: do not build now. NIP-11 is the only HTTP use; a new crate is a new
boundary he has not approved, and the pad's "Decided" is an agent's. Revisit when a second HTTP
feature (NIP-05, uploads) is actually built, and then ask him about the boundary.

Work: pad edit (remove the "Decided" claim and the item). None in code.

### relays pad: poisoned-lock panic in `Demand::drop`

Today: `Demand::drop` (`relay.rs:258-266`) calls `Shared::lock` (`:887-889`), which does
`.expect("relay state poisoned")`. The lock is poisoned only if relay code already panicked while
holding it.

His words:

> THIS DOES NOT EXIST,  IF A CALLBACK BLOCKS FOREVER THE DEV SHOULD FUCKING FIX THE CALLBACK NOT ADD SOME FUCKING INSAME MACHINERY TO PROTECT SOMETHING RETARDED!!!!

2026-08-15 07:02, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`. Same rule in AGENTS.md: "Do not add safety machinery unasked".

Verdict: RULE-DECIDED: no change. The case exists only after a bug in `fava-relay` itself; guarding
the destructor against it is protection against a bug, which he rejects. (If anyone touches
`Shared::lock` anyway, `unwrap_or_else(PoisonError::into_inner)` is the one-line, no-machinery
form; not worth its own change.)

Work: pad delete.

### relays pad `relay-refusal-reasons`: a `Refusal` enum and the `auth-required` match

Today: sends answer `Sent::Accepted { message } | Refused { message }` (`relay.rs:65-69`); a
`CLOSED`/`OK` asks for AUTH when the text before the first `:` is exactly `auth-required`
(`relay.rs:299-303`).

His words:

> 1. apps need to be able to show exactly what the relay responded both with ok=true and ok=false

2026-08-17 15:52, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

Verdict: RULE-DECIDED: no `Refusal` enum. He asks for the relay's words, which `message` already
carries; classifying them is interpretation ([Product] "Say what is"). The pad's claim that strfry
prefixes `ERROR: ` before `auth-required:` I could not verify from here; the match follows NIP-01's
prefix and stays unless a real relay is shown sending otherwise.

Work: pad delete (or keep only the strfry question, with evidence, as a one-line S fix).

### relays requested-not-met: the AUTH event check (A20)

Today: before writing AUTH the relay checks the signer's event: author, kind 22242, id, signature,
`relay` and `challenge` tags (`relay.rs:831-841`).

His words:

> Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always

2026-09-02 05:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> and plus, what if we send auth to a wrong relay? who cares? this should simply not have any protection whatsoever because who the fuck cares, seriously, all this machinery is unnecessary I'm pretty sure

2026-09-02 22:21, Claude Code session `897fd61f-1354-46bb-b87b-247d2a26e349`.

Verdict: RULE-DECIDED: delete the check. The event comes from fava's own signer path, the relay
itself judges the AUTH, and "Always" leaves no exception. Owned by Authentication; listed here
because the relays spec lists it.

Work: delete, S, `relay.rs:831-841` (keep the `required != account` check at `:824-826` only if
the authentication reviewer finds it does a job; it is the same kind of guard). Coordinate with
the authentication reviewer; one change.

### relays requested-not-met: the `generation` field and challenge-replacement guard

Today: `ConnState::generation` (`relay.rs:99-101`), bumped on a new connection (`:1266`) and on a
new challenge (`:1707-1711`), compared in `auth_result` (`:1569-1572`) and `run_session`
(`:2034-2039`).

His words:

> why call it "generation" then if it means connection? why use such obscure meaningless words?

2026-08-31 18:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

Verdict: RULE-DECIDED (name) and owned by Authentication (whether the guard stays, under the
same under-validate words quoted above). Decided there; noted here only so the relay module split
does not move it twice.

Work: see the authentication review.

### relays A7: the REQ-merge example he called wrong

Today: pending filters merge only when equal or differing in one set field (`absorb`,
`relay.rs:703-755`); `kinds:[0], authors:[1]` and `kinds:[1], authors:[2]` made together become two
REQs.

His words:

> no that's wrong -- why do you think that

2026-09-03 11:38, Pi session `01a066f1-a7cd-7654-8cc3-235978de5fae`. Answering an agent that said those two go out as one REQ with two filters.

> one of the "pending" might be kinds:[0], authors:[sussie] and the kinds:[0], authors:[alice] comes in -> they are compared and assessed they can merge so they get merged

2026-09-09 20:33, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

Verdict: NOT-A-THING. His later rule is that pending filters merge when "assessed they can
merge"; two filters differing in two fields cannot become one filter without over-fetching, and
master keeps them apart, which is the reading his 09-03 objection supports (the agent's "one REQ"
was the claim he called wrong; the agent's "live REQs are never rewritten" he confirmed on 09-14).

Work: spec: drop the "did not say which part" hedge from A7 or keep it; no code.

### relays A6 / A26 / A27: debounce length, local addresses, search, negentropy

Today: `REQ_DEBOUNCE` = 5 ms (`relay.rs:33`); no address filtering, no NIP-50, no NIP-77.

His words:

> They only get into a single REQ when they are accumulating before they get executed (a few millisecond debounce)

2026-09-14 12:03, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> * I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space -- update pad

2026-09-24 08:17, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`.

> completely remove from everything anything related to nip-50 search; it's too early to support that

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`.

Verdict: NOT-A-THING. Master matches each.

Work: none.

## Simplify / cohesion

Each item was checked on master this review; the rule named is his (quoted above) or AGENTS.md.

1. **Four pool doors for one job.** `RelayPool::relay(url)` = `relay_for(url, None)`;
   `try_relay(url)` = `try_relay_for(url, None)`; the `try_*` pair differs from the other pair only
   in panicking vs `None` after shutdown (`crates/fava-relay-pools/src/lib.rs:39-72`). Callers:
   `try_relay` only in the pool's own test (`:160`); `try_relay_for` only inside the pool;
   `relay_for` only in `fava-subscriptions/src/lib.rs:2828`. Rule: one way to do a thing; no API
   kept for tests; he does not care about shutdown semantics (today). Work: one method,
   `relay(url, account: Option<PublicKey>)`, returning a stopped relay after shutdown (A24 already
   gives a REQ on a stopped relay a closed state), so no panic and no `Option`. S; about 15 call
   sites.
2. **`Relay::is_same`** (`relay.rs:386-389`) is used only by the pool's tests and README. Rule: no
   API kept for tests. Delete; tests can compare via construction counts, as
   `concurrent_same_url_acquisition_constructs_once` already does. S.
3. **`Relay::with_reply_timeout`** (`relay.rs:369-376`) is used only by `fava-relay/src/tests.rs:1839,1921`;
   `Fava` never calls it (`crates/fava/src/lib.rs:88,103`), so no app reaches it. Rule: no API kept
   for tests. Delete; the two tests use `tokio::time::pause`/`advance` against the fixed 30 s. S.
4. **Two relay constructors.** `Relay::new` is `with_authentication(…, Decline, NoSigner)`
   (`relay.rs:307-327`), plus the `requiring_account` builder that only the pool calls, via
   `Arc::get_mut(..).expect` (`:362-367`). Rule: one door. Fold into one constructor taking the
   policy/signer and the optional account; ties to pad item 10 (`fava-assembly`). S.
5. **Stale module doc.** `relay.rs:1-9` says each pipeline "stores each event in the cache" and
   "Readers are the `Req` streams"; a `Req` yields no events and events go to `Events::accept`
   (`relay.rs:784-797`, A12). Doc fix, S.
6. **Test-only normal dependency.** `fava-transport-websocket` lists `fava-events` under
   `[dependencies]` (`Cargo.toml:10`, `BUILD.bazel:10`) but uses it only in `mod tests`
   (`src/lib.rs:243-247`). Move to dev-dependencies. S.
7. **Invented NIP-11 size cap.** `DOCUMENT_LIMIT` 1 MiB (`fava-transport-websocket/src/lib.rs:15`,
   enforced `:230-232`). Rule: "Don’t over-validate and artificially limit shit" (09-02 05:12) and
   "why can't we get rid of boundedness itself?" (2026-08-26 13:49, Pi session
   `01a03010-045c-7aeb-b3c1-9c0876893281`). Delete the cap; keep the 20 s deadline (a protocol
   timeout, Product A6). S.
8. **`channel_transport` is public test machinery** (`fava-relay/src/lib.rs:22-25`,
   `transport.rs:57-249`), used only by tests in 12 files across crates. Rule: no API kept for
   tests. He exempted Rust cargo features from his feature-flag ban (2026-08-13 09:23, Codex session
   `019ff728-c799-71e3-89b8-ef6f008c98a5`: "I don't mean rust features concept"), so gating it
   behind a `test-transport` cargo feature enabled only in dev-dependencies removes it from the app
   API with no second implementation. Low priority, S-M.
9. **`Relay::notices()` has no caller** outside its README (search `\.notices\(\)` in `crates` and
   `examples`). Not a deletion: his rule for `count` ("Don’t drop count() these are public APIs ...
   include it in the right e2e app", 2026-09-12 10:22) applies; give it an e2e use. Belongs to the
   e2e-apps reviewer.
10. **Duplicate EOSE fact in subscriptions.** `RelayReply` has `status` with an `Eosed` value and
    `eose: bool` "Compatibility projection" (`fava-subscriptions/src/lib.rs:360-369`). Resolved by
    the A29 flag change (one fact, one field); subscriptions reviewer owns the field.
11. **WebSocket channels of 32** (`fava-transport-websocket/src/lib.rs:99-100`) are bounded but
    drop nothing (back-pressure). Under "why can't we get rid of boundedness itself?" they could be
    unbounded; the relay's own queues already are (A22). Low value; list, do not prioritize.

## Summary

Counts: SETTLED 6 (A29 EOSE flag, A11 `WaitingRelay` name, A8/A31 superset coverage, A34 modules,
A17 `Present`, A35 pool vs relay). RULE-DECIDED 8 (A4/A30 relay never gives up while held + raise
backoff cap, `req-resume-since` not built, `http-requests` not built, poisoned lock no change,
`relay-refusal-reasons` no enum, AUTH event check delete, `generation` name, e2e 25 ms polls).
OPEN 1 (A32 subscription cap: wait or send anyway; option B settled out). NOT-A-THING 3
(`relay-state-without-demand` library part, A7 merge example, A6/A26/A27).

Order (dependencies, smallest first):

1. Pad and spec edits, no code: delete `req-resume-since`, `http-requests` "Decided",
   poisoned-lock, `relay-state-without-demand`, `relay-refusal-reasons`; settle A35, A7; A4/A30 text
   and the hand-off to Publications A12.
2. S code, independent: `fava-events` to dev-deps (6); NIP-11 1 MiB cap (7); stale module doc (5);
   backoff cap raise (A4).
3. S: `DocumentResult` → `Option<JsonValue>` (A17).
4. S: delete `is_same`, `with_reply_timeout`; one pool door (1); one relay constructor (4, with the
   `fava-assembly` pad item).
5. S: delete the AUTH event check, together with the authentication reviewer's `generation` item.
6. S-M: superset coverage in `covers` (A8/A31).
7. M: `ReqState` → pending/active/closed + `eosed` flag, renames included (A29, A11), taking
   `RelayReply::eose` with it.
8. M: split `relay.rs` into modules (A34), last, after 5-7 have edited the same code.
9. After his answer: A32 subscription cap.
