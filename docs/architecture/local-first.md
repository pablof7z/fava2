# Local-first operation
After Fava accepts an app action, its local results show at once. Being offline only decides when outside work can go on.
Local-first is not another owner. It follows from each owner committing its own state before it depends on another owner or on the network.


## Accepting a publication offline
`publish` asks Publications to accept one app intention. Acceptance mints a publication id, sets `created_at` if the builder has none, and commits the whole intention in one local transaction. `Committed` returns the handle. No connection, route, signature or relay answer is needed.
An aborted store transaction proves nothing was accepted and shows nothing. An indeterminate transaction returns the attempted id but cannot say whether the acceptance is durable; the Publications owner fails without showing that intention. After the app reopens the store and builds another owner, looking up that id shows whether the acceptance survived.
Being offline does not change the Event shape. A local signer can still sign. A
builder or all-zero input Event whose author has no configured signer is refused
before admission. If that signer is configured but unavailable, the publication
is accepted with its final Event and waits.


## Immediate visibility
Query, count, watch and subscribe all read one event level over retained
Publication Events and verified accepted Events. Alice's note tagging Bob shows
at once in every matching observation.
```rust
let mut notes = fava.subscribe(Filter::new().kind(Kind::TextNote).pubkey(bob))?;
let publication = fava.publish(EventBuilder::text_note("hi").tag(Tag::public_key(bob)))?;
// No network round trip is needed:
// notes.next() yields Item::Event(record): zero signature, Source::Local.
```
Admission fixed `created_at`, author and id. A builder's retained Event uses an
all-zero Schnorr signature, which says signing remains; it is not a verified
signature. Its `EventRecord` carries trusted `Source::Local`, so a filter by id,
author, kind, tag or time treats it like every other current Event.

When signing succeeds, Publications replaces only the signature after checking
that the signer returned the same author, id and body. A nonzero input Event is
retained unchanged and goes straight to Events acceptance without asking
Accounts to sign. Events then verifies id and signature before accepted storage.
If Events holds the same id, the common level uses that verified Event body and
unites its sources with `Source::Local`; the app never sees a second result or a
removal between states.

A queued replacement or NIP-09 deletion affects the common level immediately.
Signing failure, Events refusal, terminal delivery or stop changes Publication
progress but leaves the retained local Event and its replacement/deletion effect
in place. No delivery starts without successful Events acceptance.
Scoped `on_relays` decides where a subscription asks. Scoped
`exclusive_relays` independently restricts which retained relay provenance
matches it. A later winner for the same replaceable identity can remove the
event from current results, but it does not change the Publication's event id
or its deliveries.


## Work continues from current state
Acceptance exposes facts and needs. It does not run a publishing pipeline.
For Alice's offline note tagging Bob and Carol:
```text
Publications accepts the intention and one Event with an all-zero signature
→ matching observations show one local EventRecord with its final id
Routing picks r1 from the app router
→ r2 from Alice's cached relay list
→ r3 from Bob's cached relay list
→ Carol has no cached list; Outbox holds a REQ on the indexer for it
Publications durably acquires r1, r2 and r3
→ no send exists while the signature is all zero
Accounts later reports Alice's signer available
→ Publications asks Accounts to sign
→ Events verifies and stores the signed note
→ observations update that one record's signature, same id
→ the verified accepted copy enriches that record and enables delivery
→ Publications calls fava.relays().relay(r).send(note) for each and holds the futures
→ each relay connects if needed and writes the EVENT
→ a relay that sends an AUTH challenge is answered through the app's policy
→ each relay's OK is recorded as Accepted or Refused
The indexer later becomes reachable
→ it sends Carol's relay list naming r4, which is stored
→ Outbox's relay-free Fava watch wakes; Routing adds r4
→ Publications durably acquires r4 under the same publication id
→ the note is already accepted, so Publications sends it to r4
```
The order that matters holds throughout: a destination is committed, Events accepts the signed event, and Publications records that acceptance before any send starts. The r1, r2 and r3 deliveries can be answered while the indexer is unreachable, and their answers survive the later r4. A routed publication is never terminal while its route can still add relays. Publications does not fetch relay lists, open sockets or implement AUTH.


## Failure boundaries
A pubkey with no cached relay list is covered by a later router, such as `Fallback` if the app lists it, until its list arrives. Other destinations go on without waiting.
A dropped connection belongs to the relay. The relay reconnects while something holds it, and writes again each send that has not been answered. A late answer for work already dropped settles nothing. There is no attempt limit that could turn local exhaustion into a relay answer.
A relay that asks for AUTH is answered through the app's policy. If the policy declines, signing fails, or the relay rejects the AUTH, the relay's `OK` refusal is recorded as `Refused` for that exact event. That is not a relay-wide failure or a rejected Publication.
A signing refusal, an Events refusal or an Events store failure ends delivery
progress with `error()` set. The retained local Event stays in the common level,
its ordinary replacement/deletion effect stays applied, no delivery exists and
nothing retries.
Relay silence is not acceptance, refusal or a stop. A REQ stays open; a send stays `Waiting`. The publication keeps each destination and every answer so the app can read what is true now. There is no `Cancelled` outcome until an explicit cancellation is designed.
A PublicationStore error after acceptance fails the whole owner, because no further progress can be committed. The failed owner keeps its last committed facts readable and drops its sends. It starts no further signing, acceptance, routing or send. It does not make any Publication terminal. Recovery means closing and reopening the store and building another owner.


## Restart
Durable Publications rebuilds accepted work, each retained Event, acquired
destinations, signing/acceptance progress and recorded answers with their
messages. A recovered all-zero Event therefore keeps the same event id and is
immediately present as one local record while signing resumes.
When Events acceptance was already recorded, Publications sends only the `Waiting` deliveries, without waiting for routing to find those destinations again. When a signed event still awaits Events, Publications offers it to Events again; that is safe to repeat. A recorded signing or event failure stays as it is. Routing is rebuilt from the publication description.
A Publications instance that failed on its store never resumes in place. Reopening may show an indeterminate transition as fully present or absent. The attempted `PublicationId` from an indeterminate acceptance lets the app check that case. A delivery whose answer was not recorded may send the same event again.
Nothing polls for another owner or store to catch up. Signals wake dependants; dependants read current state again.
