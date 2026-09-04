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
- what each relay has answered;
- whether delivery work is still active or has ended.

The publication id does not become the event id. Rebasing after network handoff may produce another immutable event under the same publication id.

## Acceptance

Acceptance is one atomic transition:

- the intention becomes durable;
- its publication id exists;
- its routing mode is recorded as implicit or as an exact explicit relay set;
- subscriptions may derive its pending local projection;
- required signing or prior-version work becomes visible.

If durability fails, the app is not told that the publication was accepted and no pending projection appears.

This acceptance boundary makes [local-first operation](local-first.md) possible: connectivity, routing and signing availability do not delay local visibility.

## State transitions

```text
accepted
   ├── needs prior version
   ├── awaiting signer
   ├── signed
   ├── delivering
   ├── finished
   └── signing declined
```

These names are illustrative. `signed` means that Publications has a materialized candidate; it does not claim Events acceptance. Orthogonal relay outcomes remain separate rather than being compressed into one success flag.

Signer unavailability leaves the publication waiting. Explicit refusal ends signing. Relay silence is neither acceptance nor rejection.

## Promotion into Events

Signing records a candidate event and its id in Publications. It does not make the candidate an accepted event, and it does not retire the pending projection. Publications then asks Events to accept the signed event through Events' single validity operation.

Events verifies and commits independently. Its committed acceptance result returns as an input to Publications; only then does Publications retire the pending projection in its next owner-local transition and make that signed event eligible for send demand. A refusal leaves the projection eligible and creates no Events-owned match.

The ordered handoff intentionally permits an overlap after Events commits and before Publications retires its projection. Subscriptions reads both current levels, correlates the Events event with the stable `PublicationId` and current materialized event id, exposes the Events-owned match and suppresses the pending projection. Events stores no publication lifecycle. Publications retains its signed materialization for delivery but does not own whether that event is accepted or current.

A crash in the overlap preserves both facts. Recovery may replay Events acceptance idempotently, then complete the Publications transition. No cross-owner transaction or repair poll is required. Once Publications retires the projection after committed acceptance, later event replacement, deletion or expiry does not make that old pending projection eligible again.

## Acquiring destinations

An implicit publication has a live route projection, but that projection is not delivery authority. Publications wakes on a route change, rereads the complete current route and atomically unions every current choice and reason into its durable destination ledger. A committed destination becomes eligible for delivery; it does not become send demand until Events has accepted the signed candidate and Publications has consumed that result.

Acquisition is monotonic for one publication:

- a later route revision may add a relay or add another reason for an existing relay;
- it never removes an acquired relay, erases its answer or creates another publication;
- an already accepted destination is not sent again merely because another reason names it;
- restart does not require rediscovering an acquired relay before unfinished delivery resumes.

Semantic send demand is derived from the conjunction of:

```text
current Events-accepted signed event × committed unfinished destination
```

Before signing, destinations may be acquired and remain inspectable, but no `EVENT` wire work exists. A signed candidate still creates no wire work while Events acceptance is outstanding. Once Events has committed it and Publications has consumed that result, every unfinished acquired destination becomes send demand. A destination acquired later becomes demand immediately when that same accepted signed event is still current.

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

Every signed event's acquired destinations progress independently. Unreachable discovery cannot suspend delivery already possible elsewhere.

## Routing settlement

Route knowledge and relay outcomes are orthogonal. An implicit publication does not finish merely because all currently acquired destinations answered while a router input is still unsettled. For the outbox router, `EOSE` may settle replay for one exact discovery source; it does not establish a global missing list and does not turn the source into a known-empty list.

The publication's route handle exposes current routing knowledge. Publications owns only the durable destinations it has acquired and the completion decision that depends on that knowledge; it does not copy accepted-list or source-progress truth out of Routing.

An explicit publication has no route handle. Acceptance durably records exactly the supplied relays, including an explicitly empty set. No router runs, no outbox discovery begins, and later route or relay-list changes cannot extend it.

## Replaceable edits

An edit names an event coordinate and carries portable operations. It is applied to the newest accepted winner plus earlier local edits for that coordinate.

Edits for one coordinate are ordered by durable acceptance. A newly arriving remote winner causes remaining edits to be applied again in that order.

Not finding a prior version never authorizes building an empty replacement. Deliberate reset is a different operation and says explicitly that prior contents may be discarded.

## App-facing shape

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

- whether signing is waiting, complete or refused;
- the current event id, when one exists;
- each attempted relay;
- why that relay was selected;
- whether the relay accepted, refused or has not answered;
- which intended recipients were reached through which relays.

For implicit work, the associated route separately exposes accepted-list existence, source-scoped replay progress and unresolved inputs.

Connection state is read from relays rather than copied into the publication.

## Does not own

- account selection;
- signer availability;
- connection state;
- accepted network events;
- the app's judgment about whether an outcome is desirable.
