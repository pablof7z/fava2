# Publications
A publication is one durable app intention to deliver one Nostr event. Its complete input may still need signing, or it may already be signed.


## Owned state
- a stable publication id created at acceptance;
- the event author, selected for input that needs signing or fixed by a signed event;
- one complete unsigned `EventBuilder` or one exact signed `Event`;
- signature progress when signing is required;
- at most one produced or supplied Nostr event id;
- whether its pending local projection remains eligible;
- every acquired relay destination and why it was chosen;
- each relay answer or local stop for that exact event id.
The publication id does not become the event id. Acceptance fixes the complete event input; later Events winners cannot mutate it or add another event id.


## Acceptance
Acceptance mints a `PublicationId` before one store transaction attempts to record:
- the complete intention;
- that publication id;
- its one `WriteRelays` value as `Routed` or as `To` with an exact relay set;
- pending-projection eligibility;
- required signing or Events-acceptance work.
`Committed` means the complete transition is durable; only then does `publish` return a `Publication`, Subscriptions derive its pending projection and effects begin.
An `Aborted` acceptance proves that no part became durable and the store remains usable. `publish` returns the attempted id with that exact failure, nothing becomes visible, and Publications can accept later work. An `Indeterminate` acceptance means the complete transition may be durable or absent. `publish` returns the attempted id and failure, the current Publications instance fails without exposing the unconfirmed intention, and reconstruction from a reopened store is the only way to learn whether that id exists.
This acceptance boundary makes [local-first operation](local-first.md) possible: connectivity, routing and signing availability do not delay local visibility, while storage uncertainty is never called acceptance.

## PublicationStore failure
A `PublicationStore` transaction has three semantic results:
```text
Committed     → the complete transition is durable
Aborted       → the transition is absent and the store remains usable
Indeterminate → the complete transition may be durable or absent; reopen is required
```
A store may return `Aborted` only when it proves both absence and continued usability. Any other returned failure is `Indeterminate`. Physical atomicity still permits only the complete transition or none of it; `Indeterminate` means the caller cannot know which one survived. A successful durable commit must never be reported as `Aborted`.

After a Publication has been accepted, either failure irreversibly moves that Publications instance from `Running` to `Failed`. Even a known abort cannot remain live: the signer, Events, Route or Relay result that caused the transition is an edge whose owner has no honest future wake on which to try again. The failure is owner-wide because every accepted Publication depends on the same store. It is not a materialization ending, relay outcome or Publication terminal.

A failed instance freezes every previously committed Publication fact and keeps those facts readable. Subscriptions continues deriving pending projections from that durable state. Publications exposes no new signing, Events-acceptance, route-acquisition, projection-retirement or send demand. Fava's attachment withdraws existing send claims as well as preventing new ones, retaining observed outcomes separately from resource demand. New `publish` calls return the current owner failure. The owner failure becomes readable before its change signal wakes root and Publication handles, so an app cannot wait forever on unchanged terminality.

There is no in-place retry, resume or repair operation. The app closes the failed store instance, reopens it and constructs another Publications owner. That owner reads whichever complete transactions survived and resumes only from durable state. Old handles remain attached to the failed instance. Lookup by the attempted `PublicationId` lets an app reconcile an indeterminate acceptance after reconstruction. This is reconstruction, not repeating the failed transition, and nothing polls.

## State transitions
The one materialization occupies one explicit state. An `EventBuilder` follows:
```text
waiting for signer
→ signing
→ awaiting Events acceptance
→ accepted by Events
```
An already signed `Event` skips signing and starts at `awaiting Events acceptance` with its immutable event id. Signing may instead end as `SigningRefused`. Events may return `EventRefused` for a bad id or signature, or `EventAcceptanceFailed` when its store cannot commit. These endings apply to the current materialization, not to the already accepted Publication and not to any relay delivery. They retain the pending projection and create no send demand.
An unsigned input is admitted only when its chosen account already has an
attached signer; otherwise `PublishError::NoSigner` returns before any durable
publication exists. An attached signer may still be temporarily unavailable,
which leaves the admitted materialization waiting. None of the three endings
retries automatically; another attempt is another Publication rather than a
reopening of this identity. Orthogonal relay outcomes remain separate rather
than being compressed into one success flag. Relay silence is neither
acceptance, refusal nor a local stop.

At construction, Publications reads its complete durable level and observes
Accounts and Events wake signals itself. A recovered `WaitingForSigner`
publication resumes only when Accounts reports its exact stored author
available; it needs no unrelated query, publication or root advancement call.
Publications commits `Signing` before asking Accounts to sign, performs that
call outside its transition lock, and accepts a completion only while the same
publication id, author and `Signing` phase remain current in a running owner.
An unavailable signer returns the work to waiting. A late completion after an
owner failure or another phase change changes nothing.


## Promotion into Events
Signing records a candidate event and its id in Publications. It does not make the candidate an accepted event, and it does not retire the pending projection. An already signed input records those exact bytes and begins at the same boundary without asking Accounts to sign. Publications then asks Events to accept the signed event through Events' single validity operation.
Events verifies and commits independently. Its committed acceptance result returns as an input to Publications; only then does Publications retire the pending projection in its next owner-local transition and make that signed event eligible for send demand. A bad id or signature returns `EventRefused`; inability to commit Events state returns `EventAcceptanceFailed`. Publications durably records that exact materialization ending. The projection remains eligible, no Events-owned match appears and no delivery entry or send demand is created.
The ordered handoff intentionally permits an overlap after Events commits and before Publications retires its projection. Subscriptions reads both current levels, correlates the Events event with the stable `PublicationId` and current materialized event id, exposes the Events-owned match and suppresses the pending projection. Events stores no publication lifecycle. Publications retains its signed materialization for delivery but does not own whether that event is accepted or current.
A crash in the overlap preserves both facts. Recovery may replay Events acceptance idempotently only while the durable state remains `AwaitingEventAcceptance`, then complete the Publications transition. A recorded refusal or failure is not replayed automatically. No cross-owner transaction or repair poll is required. Once Publications retires the projection after committed acceptance, later event replacement, deletion or expiry neither makes that old pending projection eligible again nor withdraws the Publication's exact durable delivery obligation.


## Acquiring destinations
An implicit publication retains the same live `fava_routing::Route` exposed for read routing, but that read-only view is not delivery authority. `PublicationRoutes` supplies it; Publications wakes on a route change, rereads the complete current route and atomically unions every current choice and reason into its durable destination ledger. A committed destination becomes eligible for delivery; it does not become send demand until Events has accepted the signed candidate and Publications has consumed that result.
Acquisition is monotonic for one publication:
- a later route revision may add a relay or add another reason for an existing relay;
- it never removes an acquired relay, erases an event-qualified answer or creates another publication;
- an already accepted destination is not sent the same event again merely because another reason names it;
- restart does not require rediscovering an acquired relay before unfinished delivery resumes.
Semantic send demand is derived from the conjunction of:
```text
the Publication's Events-accepted signed event × committed destination whose delivery is unfinished
```
Before signing, destinations may be acquired and remain inspectable, but no `EVENT` wire work exists. A signed candidate still creates no wire work while Events acceptance is outstanding. Once Events has committed it and Publications has consumed that result, every acquired destination without a terminal answer for that exact event id becomes send demand. A destination acquired later becomes demand immediately when that same accepted signed event is still current.
A newer accepted winner for the same replaceable coordinate changes Events' current query result but does not change this Publication. Its one accepted event remains the exact durable delivery obligation. Publications neither rematerializes it nor withdraws its send demand; the app may construct and publish another complete update from the newer `EventRecord`.
Accepted, relay-refused and locally stopped are terminal for one exact durable
delivery; waiting is unfinished. A local stop contains only Relays' exact
authentication stop, retaining the triggering answer and `AuthenticationEnd`.
It cannot stand for a relay acceptance/refusal or ordinary claim release.

After EVENT write submission, write failure, connection loss or the reply
deadline ends that `RelaySend` as Unconfirmed. Only failures before write
submission can retry within the same send episode. Authentication-required
resumption follows its explicit operation rule.

Current implementation mismatch: the attachment maps every retained
`RelaySendPhase::Ended` to durable `DeliveryState::Stopped`, including
Unconfirmed. This mapping predates the demand refactor. Consequently the current
code does not leave that destination Waiting for reconstruction, and the earlier
AUTH-only description of Stopped is not implemented. Local `Released` is now
filtered out before durable recording. The ownership/policy discrepancy must be
resolved explicitly; pooling and shutdown do not by themselves settle it.
This ordering closes both boundaries: transient routing knowledge cannot create unrecorded delivery, and neither an unsigned draft nor an unaccepted signed candidate can reach Relays as `EVENT` work. Relays never sends a publication directly from a route projection or from a destination without an Events-accepted signed event.
### Staged result
```text
one implicit publication acquires:
  r1 from the app router
  r2 from the event author's cached kind 10002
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
The Publication's Events-accepted event has independent destination progress. Unreachable discovery cannot suspend delivery already possible elsewhere.


## Exact terminality
Terminal means that this Publication can produce no later Publications-owned state under the current design. It does not mean success and does not replace the exact materialization and delivery outcomes.
`PublicationState::is_terminal()` is true exactly when the Publication has `WriteRelays::To(D)` and either:
- materialization ended as `SigningRefused`, `EventRefused` or `EventAcceptanceFailed`; or
- materialization is `Accepted { event_id }` and every relay in the fixed set `D` has that same event id in `DeliveryState::Accepted`, `Refused` or `Stopped`.
The predicate becomes true in the same Publications transaction that records the materialization ending or final terminal delivery. At the lower-level Publications owner, a represented `To([])` becomes terminal when materialization is accepted, or when materialization ends earlier, so no synthetic `NoDestination` outcome is created. Fava's app boundary rejects a new explicit-empty request before this owner accepts it. `all_destinations_accepted()` is stricter: it is true only for a non-empty fixed set whose exact deliveries are all `Accepted`. A refusal or stop may make `is_terminal()` true but can never make `all_destinations_accepted()` true.
These derived values add no stored aggregate outcome. Publications remains the sole owner of the complete state from which they are answered. Retrying an ended explicit Publication is not another transition on its identity; an app that wants another attempt accepts another Publication, using the prior signed event as `Signed(Event)` when the exact bytes must be retried. The new Publication has another `PublicationId` even when its `EventId` is identical. The prior terminal identity remains terminal and contributes no send demand; Subscriptions may correlate both identities with the one accepted Event without duplicating that event match. An unfinished pre-submission attempt remains Waiting. Post-submission uncertainty currently becomes Stopped through the assembly mapping described above; it must not be documented as preserved Waiting.
A routed Publication is never terminal under this predicate, even when every current delivery is terminal and its Route is currently `Settled`. Its live Route may still add a destination or another reason. Closing routed work therefore still requires a separately designed boundary and a rule for abandoning destinations that remain unreachable. Neither can be inferred from silence, elapsed time, `EOSE`, current Route settlement or current delivery outcomes.
The Publication's `Route` handle is deliberately narrow: it exposes the retained route revision and its current relay/reason destinations. It is the same `fava_routing::Route` used by read routing, not a publication projection or compatibility type. Publications consumes that complete level into its durable ledger; it does not copy accepted-list, source-progress, supporting-query or Router-contribution truth out of routing. Those read-side facts remain on the route. An explicit Publication has no Route handle because its one `WriteRelays::To` value durably records exactly the supplied relays. No Router runs, no outbox discovery begins, and later route or relay-list changes cannot extend it. Fava rejects an empty explicit set as an app-boundary error. Dropping either handle is not cancellation, and the current design exposes no cancellation operation.


## Replaceable updates
A replaceable update is complete before `publish`. A pure protocol constructor receives the app-selected accepted `EventRecord`, preserves every source field it does not deliberately change, and returns one complete `EventBuilder`. Publications persists that builder and never interprets the protocol or asks Events for a newer base.
The app normally selects the best-known current record from its Subscription immediately before constructing the update. This is optimistic, not serialized: another winner may arrive before or after acceptance. That winner changes Events' current result but never mutates the accepted Publication, which still signs and delivers at most one event. If the app wants to incorporate the newer winner, it constructs another complete update and accepts another Publication. Two concurrent Publications for one coordinate remain independent: each produces at most one event id and keeps its own delivery obligation while Events alone chooses the current NIP-01 winner.
To update the same replaceable coordinate, the app signs as the source record's author. Selecting another account creates that account's distinct coordinate; Fava does not pretend otherwise. Deliberate first-value or reset constructors are separate complete builders and say explicitly that no prior contents are being preserved.


## Builder construction
`fava-publications` extends the ordinary `nostr::EventBuilder`; it does not introduce a second builder or publication lifecycle. Its one `tag_value` operation accepts a raw `Tag`, a public key, a complete accepted reference or a protocol-owned tag value such as `SimpleGroup`. Raw rows remain exact while typed values expand to their complete applicable Nostr rows.

`AcceptedEventReference` starts with an Events-owned `EventRecord`. It keeps a relay hint only when the record has exactly one occurrence; callers can instead provide an explicit hint. It never ranks multiple factual occurrences. `reply` and `repost` consume this complete target: replies produce the marked NIP-10 or scoped NIP-22 root/parent rows, and reposts produce NIP-18 kind 6 or kind 16 references. A repost requiring relay material fails when neither the exact target nor the caller supplies it. Construction returns an ordinary builder and starts no signing, publication, routing or relay work.


## App-facing shape
One `PublicationInput` carries a complete `EventBuilder` or already signed `Event` plus one `WriteRelays` value. `Fava::to` and protocol constructors contribute to this same value; there is no separate relay argument or hidden protocol destination list. `with_account` chooses the author only for input that still needs signing. It cannot rewrite an Event's signed author; that author also remains the account required by its send demand.
```rust
// Illustrative only.
let publication = fava.publish(article).await?;
let follow = fava
    .with_account(current_follow.record().event().pubkey)
    .publish(follows::add(current_follow.record(), alice))
    .await?;
let signed = fava.with_account(bob).sign(note).await?;
let signed_publication = fava.to([relay]).publish(signed).await?;
publication.current();
publication.changed().await;
publication.route(); // Some(route) for implicit work; None for explicit work
loop {
    let state = signed_publication.current();
    if let PublicationsCondition::Failed(failure) = &state.condition {
        return Err(report_and_restart(failure));
    }
    if state.is_terminal() {
        render_exact_outcomes(state);
        break;
    }
    signed_publication.changed().await;
}
```
`is_terminal()` is a level read, not a notification result: the app rereads it after each wake. For a fixed non-empty set, `all_destinations_accepted()` separately answers whether every exact relay accepted the event. Terminal refusal or stop remains terminal without masquerading as acceptance. Owner failure is orthogonal and never makes either predicate true; every wait that depends on further Publication progress must inspect `PublicationsCondition` first.
The app supplies one complete publication input. A protocol update function may consume the `EventRecord` already present in the app's current Subscription; Publications does not fetch another version, interpret the change, request signatures directly, choose implicit destinations or require the app to resume work after restart.

## Signed authors outside Accounts
`Signed(Event)` is accepted without looking up its author in Accounts. After Events accepts its id and signature, it creates ordinary send demand even when no Account or signer exists for that author. This is not an alternative signing door: Fava never signs or alters the supplied bytes.
The event author remains the required Connection account. An unauthenticated relay can accept the event normally. If the relay instead blocks that send on NIP-42, Relays exposes the same author as `required_account`; another Account cannot authenticate the send, and the exact delivery may stop without changing the accepted Publication.


## Derived values
An app may inspect:
- whether the Publications instance is `Running` or has irreversibly `Failed` with an exact store failure;
- whether materialization waits for a signer, is signing, awaits Events acceptance, was accepted, was refused by signing or Events, or failed because Events could not commit;
- the event id, when one exists;
- that event's state at each relay;
- why that relay was selected;
- whether that exact event delivery is waiting, accepted, refused by the relay or stopped locally;
- whether a fixed-destination Publication is terminal without treating terminal as success;
- whether every member of a non-empty fixed destination set accepted the event;
- which intended recipients were reached through which relays.
For implicit work, the associated route separately exposes accepted-list existence, per-relay source state and unresolved inputs. `is_terminal()` and `all_destinations_accepted()` both remain false for routed work because its destination set is open. Publications failure is owner lifecycle, not another Publication outcome.
Connection state is read from relays rather than copied into the publication.

## Does not own
- account selection;
- signer availability;
- connection state;
- accepted network events;
- the app's judgment about whether an outcome is desirable.
