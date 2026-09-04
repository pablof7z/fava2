# Publications

A publication is one durable app intention to create or change a Nostr event and deliver the resulting signed event.

## Owned state

- a stable publication id created at acceptance;
- the acting account;
- an event draft or portable edit;
- signature progress;
- every materialized Nostr event id produced while rebasing;
- whether the current materialization remains eligible as a pending local projection;
- every acquired relay destination and why it was chosen;
- each relay answer or local stop for each exact materialized event id.

The publication id does not become the event id. Rebasing after network handoff may produce another immutable event under the same publication id.

## Acceptance

Acceptance is one atomic transition:

- the intention becomes durable;
- its publication id exists;
- its one `WriteRelays` value is recorded as `Routed` or as `To` with an exact relay set;
- subscriptions may derive its pending local projection;
- required signing or prior-version work becomes visible.

If durability fails, the app is not told that the publication was accepted and no pending projection appears.

This acceptance boundary makes [local-first operation](local-first.md) possible: connectivity, routing and signing availability do not delay local visibility.

## State transitions

Each current materialization occupies one explicit state:

```text
needs prior event
→ waiting for signer
→ signing
→ awaiting Events acceptance
→ accepted by Events
```

Signing may instead end as `SigningRefused`. Events may return `EventRefused` for a bad id or signature, or `EventAcceptanceFailed` when its store cannot commit. These endings apply to the current materialization, not to the already accepted Publication and not to any relay delivery. They retain the pending projection and create no send demand.

Signer unavailability leaves the materialization waiting. None of the three endings retries automatically; a future resume operation would be a new explicit policy and is not part of this design. A later rebase creates a successor materialization under the same Publication. Orthogonal relay outcomes remain separate rather than being compressed into one success flag. There is currently no aggregate `Finished` state. Relay silence is neither acceptance, refusal nor a local stop.

## Promotion into Events

Signing records a candidate event and its id in Publications. It does not make the candidate an accepted event, and it does not retire the pending projection. Publications then asks Events to accept the signed event through Events' single validity operation.

Events verifies and commits independently. Its committed acceptance result returns as an input to Publications; only then does Publications retire the pending projection in its next owner-local transition and make that signed event eligible for send demand. A bad id or signature returns `EventRefused`; inability to commit Events state returns `EventAcceptanceFailed`. Publications durably records that exact materialization ending. The projection remains eligible, no Events-owned match appears and no delivery entry or send demand is created.

The ordered handoff intentionally permits an overlap after Events commits and before Publications retires its projection. Subscriptions reads both current levels, correlates the Events event with the stable `PublicationId` and current materialized event id, exposes the Events-owned match and suppresses the pending projection. Events stores no publication lifecycle. Publications retains its signed materialization for delivery but does not own whether that event is accepted or current.

A crash in the overlap preserves both facts. Recovery may replay Events acceptance idempotently only while the durable state remains `AwaitingEventAcceptance`, then complete the Publications transition. A recorded refusal or failure is not replayed automatically. No cross-owner transaction or repair poll is required. Once Publications retires the projection after committed acceptance, later event replacement, deletion or expiry does not make that old pending projection eligible again.

## Acquiring destinations

An implicit publication has a live route projection, but that projection is not delivery authority. Publications wakes on a route change, rereads the complete current route and atomically unions every current choice and reason into its durable destination ledger. A committed destination becomes eligible for delivery; it does not become send demand until Events has accepted the signed candidate and Publications has consumed that result.

Acquisition is monotonic for one publication:

- a later route revision may add a relay or add another reason for an existing relay;
- it never removes an acquired relay, erases an event-qualified answer or creates another publication;
- an already accepted destination is not sent the same event again merely because another reason names it;
- restart does not require rediscovering an acquired relay before unfinished delivery resumes.

Semantic send demand is derived from the conjunction of:

```text
current Events-accepted signed event × committed destination whose delivery for that event is unfinished
```

Before signing, destinations may be acquired and remain inspectable, but no `EVENT` wire work exists. A signed candidate still creates no wire work while Events acceptance is outstanding. Once Events has committed it and Publications has consumed that result, every acquired destination without a terminal answer for that exact event id becomes send demand. A destination acquired later becomes demand immediately when that same accepted signed event is still current.

A rebase may produce and locally accept another immutable event under the same publication id. That successor creates a new delivery entry for every acquired destination, including relays that accepted its predecessor. In the same Publications transition that makes the accepted successor current, predecessor send demand is withdrawn and successor demand becomes visible. A predecessor not yet handed off leaves Relays without an outcome. One already awaiting `OK` may still consume that exact Connection-qualified answer, but socket loss does not recreate it because it is no longer current demand. Its durable delivery remains `Waiting` unless the relay actually answered; withdrawal is not a relay fact or a `Cancelled` ending. An `OK` or refusal is applied only to the event id named by the relay, so a late answer for the predecessor cannot settle the successor. Prior answers remain inspectable rather than being overwritten.

Accepted, relay-refused and locally stopped are terminal for one exact event delivery; waiting is unfinished. An authentication decline, refusal or local authentication failure is recorded as the local stop returned by Relays, so persistent send demand does not immediately recreate the same failed wire work. Connection loss does not stop a delivery: it remains waiting and may hand off the same immutable event id on a replacement Connection. Relay silence likewise leaves it waiting. Neither a failed-attempt count nor elapsed acknowledgement time creates an outcome. A stopped delivery is not retried merely because the Connection changes; a newly materialized successor has its own delivery entry and may try that relay again. None of this rejects the Publication or affects another destination.

This ordering closes both boundaries: transient routing knowledge cannot create unrecorded delivery, and neither an unsigned draft nor an unaccepted signed candidate can reach Relays as `EVENT` work. Relays never sends a publication directly from a route projection or from a destination without an Events-accepted signed event.

### Staged result

```text
one implicit publication acquires:
  r1 from the app router
  r2 from the acting author's cached kind 10002
  r3 from the first recipient's cached kind 10002
the discovery indexer is unreachable
  → r1, r2 and r3 can receive the signed event
  → their answers remain on the publication
  → the later recipient remains unresolved
the indexer later yields that recipient's kind 10002 naming r4
  → Publications acquires r4 under the same publication id
  → r4 receives the same signed event id
  → accepted outcomes for r1, r2 and r3 are unchanged
```

Every Events-accepted materialization has independent destination progress. Unreachable discovery cannot suspend delivery already possible elsewhere.

## No invented completion

Route knowledge and relay outcomes are orthogonal. Terminal current deliveries do not finish an implicit Publication while its live Route may still add a destination. A currently `Settled` Route is not a closed destination set: a later live event may change it. A portable edit may also produce another materialized event whose deliveries are independent.

A Publication-level terminal would therefore require an explicit boundary after which no route revision or rebase may create more work, plus the still-unsettled rule for when unreachable destinations are abandoned. Neither can be inferred from silence, elapsed time, `EOSE`, current Route settlement or terminal deliveries. Until that policy is designed, `PublicationState` exposes signing, the live Route and exact event-qualified delivery facts without an aggregate `Finished` value. This removes a false promise rather than dropping the requirement that a Publication eventually become forgettable.

The publication's Route handle exposes current target resolution, supporting Query states and Router contributions. Publications owns only the durable destinations it has acquired and event-qualified deliveries; it does not copy accepted-list or source-progress truth out of Routing.

An explicit publication has no route handle. Its destination set is closed at acceptance because its single `WriteRelays::To` value durably records exactly the supplied relays, including an explicitly empty set. No router runs, no outbox discovery begins, and later route or relay-list changes cannot extend it. Even here, signing and exact deliveries remain the public facts; the architecture does not invent one aggregate outcome before defining whether signer refusal, relay refusal and local stops count as completion. Dropping its handle is not cancellation, and the current design exposes no cancellation operation.

## Replaceable edits

An edit names an event coordinate and carries portable operations. It is applied to the newest accepted winner plus earlier local edits for that coordinate.

Edits for one coordinate are ordered by durable acceptance. A newly arriving remote winner causes remaining edits to be applied again in that order.

Not finding a prior version never authorizes building an empty replacement. Deliberate reset is a different operation and says explicitly that prior contents may be discarded.

## App-facing shape

One `PublicationInput` carries the draft or portable edit plus one `WriteRelays` value. `Fava::to` and protocol constructors contribute to this same value; there is no separate relay argument or hidden protocol destination list.

```rust
// Illustrative only.
let publication = fava.publish(article).await?;
let follow = fava.with_account(bob).publish(follows.add(alice)).await?;
publication.current();
publication.changed().await;
publication.route(); // Some(route) for implicit work; None for explicit work
```

The app states what it wants published. It does not fetch prior versions, maintain optimistic copies, request signatures, choose implicit destinations or resume work after restart.

## Derived values

An app may inspect:

- whether materialization needs a prior event, waits for a signer, is signing, awaits Events acceptance, was accepted, was refused by signing or Events, or failed because Events could not commit;
- the current event id, when one exists;
- each materialized event attempted at each relay;
- why that relay was selected;
- whether that exact event delivery is waiting, accepted, refused by the relay or stopped locally;
- which intended recipients were reached through which relays.

For implicit work, the associated route separately exposes accepted-list existence, source-scoped replay progress and unresolved inputs.

Connection state is read from relays rather than copied into the publication.

## Does not own

- account selection;
- signer availability;
- connection state;
- accepted network events;
- the app's judgment about whether an outcome is desirable.
