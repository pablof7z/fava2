# Local-first operation
After Fava accepts an app action, its local consequences become visible immediately; network availability determines only when outside work can progress.
Local-first is not another owner. It is the consequence of each owner committing its own truth before depending on another owner or an outside effect.


## Accepting a publication offline
`publish` asks Publications to accept one app intention. Acceptance mints its stable publication id and attempts to commit the complete intention in one local transaction. `Committed` makes it available to Subscriptions and returns its handle; no connection, route, signature or relay answer is required.
An aborted store transaction proves nothing was accepted and makes nothing visible. An indeterminate transaction returns the attempted id but cannot say whether the complete acceptance is durable; the current Publications owner fails without exposing that unconfirmed intention. After the app reopens the store and constructs another owner, lookup by that id reveals whether acceptance survived. Storage uncertainty is never called local acceptance.
Being offline does not itself make a publication unsigned. A local signer may
still sign. A selected account with no attached signer is rejected before
publication admission; if its attached signer is unavailable because it needs
the network, the publication remains accepted and awaiting that signer.

## Immediate visibility
Subscriptions derive matching results from Publications as well as Events. An accepted kind `1` with a `p` tag therefore appears immediately in every open subscription whose known filters match it.
```rust
// Illustrative only.
let notes = fava.subscribe(
    Query::events([Filter::new().kind(Kind::TextNote).pubkey(bob)]),
)?;
let mut note_changes = notes.live();
let publication = fava.publish(
    EventBuilder::new(1).tag(["p", bob]),
).await?;
// No network round trip is needed.
notes.snapshot().accepted().values();
publication.snapshot();
```
Before signing, the subscription entry is a pending projection of the publication. It carries the known author, kind, tags and content, its publication id, and the fact that no event id or signature exists yet. It is not copied into Events and is not presented as a verified Nostr event.
Only known fields can satisfy a filter. A filter by event id cannot match before signing creates that id.
When signing succeeds, Publications records the signed materialization and candidate event id. An already signed `Event` enters the same state directly: Publications durably records its exact bytes and starts at Events acceptance without asking Accounts to sign. Its signature fixes the author, regardless of the current account or any account later selected for other work. The pending projection remains visible and is still not an accepted event. Events then verifies and commits the signed event independently, without waiting for a relay.
That commit may briefly overlap with the still-eligible pending projection. Subscriptions correlates the two through Publications' stable publication id and current materialized event id, exposes the Events-owned match and suppresses the Publication match. After Events returns committed acceptance, Publications retires the projection in its next local transition. If Events instead refuses a bad id or signature, or cannot commit its store, Publications records that materialization ending and keeps the pending projection visible. No send demand exists. The app never sees both the pending and accepted forms as two actions and never sees a gap.
Local Events acceptance records no relay occurrence. An `only_from` selection therefore excludes every pending stage and the locally accepted event until Events records an occurrence at the required relay. A later winner for the same replaceable coordinate may remove that event from current Subscription results, but it neither restores the retired pending projection nor changes the Publication's exact event id or delivery obligation.


## Work continues from current state
Acceptance exposes facts and needs. It does not run a publishing pipeline.
For the offline kind `1` example:
```text
Publications accepts the intention
→ matching Subscriptions show its pending projection
Routing immediately exposes r1 from the app router
→ r2 from the event author's cached kind 10002
→ r3 from the first recipient's cached kind 10002
→ another recipient has no accepted list and remains unresolved
Publications atomically acquires r1, r2 and r3
→ while the publication is unsigned, no send demand exists
Accounts later reports the signer available
→ Publications asks Accounts to sign
→ Publications records the signed candidate; its pending projection remains visible
→ Events independently verifies and commits the signed event locally
→ matching Subscriptions prefer the Events-owned match during any overlap
→ Events returns committed acceptance to Publications
→ Publications retires the pending projection in its next transition
→ Publications exposes semantic send demand for r1, r2 and r3
→ Relays translates it into EVENT wire work
→ it reuses compatible Connections or creates them and sends when each permits
→ an authentication challenge changes one exact physical Connection state
→ the one app policy decides whether and as whom to authenticate
→ accepted authentication wakes compatible wire work without Publications retrying
→ relay answers return as relay state and event-qualified publication delivery state
The discovery indexer later becomes reachable
→ the supporting explicit subscription receives the later recipient's kind 10002
→ Events accepts the list naming r4
→ Routing adds r4 and wakes Publications
→ Publications durably acquires r4 under the existing publication id
→ because the signed event already exists, Publications exposes send demand for r4
→ Relays sends that same event id to r4
```
Independent transitions may overlap, but their declared gates remain ordered: a destination must be committed, Events must accept the signed candidate, and Publications must consume that result before send demand exists. The exact `r1`, `r2` and `r3` deliveries can become terminal while discovery is unreachable; their outcomes survive the later acquisition of `r4`. That does not make the routed Publication terminal while its Route may still add work. No root loop advances the sequence, and Publications does not fetch relay lists, open sockets, implement authentication or classify connection failures.


## Failure boundaries
A missing kind `10002` remains unresolved while any required discovery relay is `Pending`. Other current destinations continue without waiting for it.
An accepted kind `10002` that selects no applicable relay is known-empty. No accepted list after an exact indexer becomes `Live` is only absence from that relay's stored-event phase. It is not an empty list or proof of global absence, and the live subscription may still receive a list later.
A connection failure belongs to Relays. It ends one physical Connection and changes affected wire work, not the accepted publication or its local visibility. Other Connections and relay destinations continue independently. Only unfinished work returns to connection waiting; work already stopped, accepted or refused is not recreated merely because a socket changes. Continuing unfinished demand may create a replacement Connection and wire work; stale `EOSE`, `CLOSED`, `OK` or authentication results naming the ended Connection can settle nothing. The first design keeps trying after awaited backoff while that demand remains. It has no finite attempt ceiling that could misstate local exhaustion as a relay answer.
An app decline, relay refusal of AUTH or local failure to answer ends only exact wire work blocked on that challenge occasion. A Publication records that exact event delivery as locally stopped, so its durable demand does not immediately recreate the same work. It is not a relay-wide failure or a rejected Publication.
A signing refusal, Events refusal or Events store failure ends only the current materialization. The pending projection remains visible with that inspectable ending, no delivery exists, and no automatic retry begins. None rewrites the original app intention into a claim that the local publication never existed.
Relay silence is not acceptance, rejection or a local stop. A live read stays before `EOSE` or `Live` after it; a live send stays awaiting `OK`. The publication retains each destination and every event-qualified outcome so the app can read what is true now. No `Cancelled` outcome exists until an explicit app cancellation transition is designed.
A PublicationStore error after acceptance is owner-wide because further progress cannot be committed. The failed owner keeps every last committed Publication fact and pending projection readable but exposes no further signing, acceptance, routing or send effect. Its condition wakes dependants; it does not make any Publication terminal. Recovery requires closing and reopening the store and constructing another owner, never polling or retrying inside the failed instance.

## Restart
Durable Publications reconstructs accepted work, acquired destinations, materialization state, pending-projection eligibility and recorded event-qualified outcomes after restart. This includes the exact bytes of an already signed input. When Events acceptance had already been consumed, it resumes only unfinished delivery without waiting for routing to rediscover those destinations. When a signed candidate still awaits that result, Publications exposes no send demand and may replay Events acceptance idempotently. A recorded materialization refusal or failure remains stopped and is not replayed. Subscriptions reads both current owner states: it immediately derives the pending projection when no accepted Event exists, or prefers the accepted Event during an overlap. Implicit Routing and unresolved discovery are rebuilt from the publication description.
A Publications instance that failed on its store never resumes in place. Reopening and reconstructing may reveal an indeterminate transition as completely present or absent. The attempted `PublicationId` returned from indeterminate initial acceptance lets the app reconcile that exact case; old handles remain failed. Unfinished delivery reconstructed from durable state may send the same immutable event id again when the prior relay answer was not recorded.
Nothing polls for another owner or store to catch up. Signals wake dependants; dependants reread current state.
