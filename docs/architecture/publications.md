# Publications

A Publication is one durable intention to deliver one exact Nostr event. The
`fava-publications` crate owns that intention from admission through signing,
local Events acceptance, route acquisition, relay sends, and each relay's answer.
`fava` does not advance or translate this work.

## Owned state

```text
PublicationId
author
one complete Event from admission onward
the error, if signing or the event failed
monotonic set of destination relay URLs
whether routing may add destinations
map of relay URLs that answered to their exact `Sent` answer
whether work was explicitly stopped
```

A caller reads the retained Event from `PublicationState::event()` from the
moment admission succeeds. `error()` reports signing failure or an Events
refusal/storage failure; `destinations()` and `answers()` report delivery.
A destination absent from the answer map is unanswered. A present answer is
`Accepted { message }` or `Refused { message }`, preserving the relay's exact
message.

The publication ID is not the event ID. Router identity and destination reasons
are not publication state.

## Admission, signing and acceptance

One store transaction admits the complete intent. `Committed` makes it visible;
`Aborted` proves it absent; `Indeterminate` fails the owner until the store is
reopened because the intent may or may not exist.

Admission resolves the author, sets `created_at` when the builder left it
empty, calculates the final id, and stores one Event. A builder uses an
all-zero Schnorr signature. An input Event with a nonzero signature is stored
unchanged at this boundary; it is not called signed or verified merely because
its bytes are nonzero. A builder or all-zero input Event requires a configured
signer before admission.

```text
builder or all-zero Event          event() = final Event with zero signature
       |
       | Accounts signs a transient builder reconstructed from that Event
       +---- rejection/wrong result ------> error() = Signing(message)
       v
same Event id and body, real signature
       |
       | Events::accept(exact Event)
       +---- bad id/signature ------------> error() = Event(message)
       +---- storage failure -------------> error() = Event(message)
       v
accepted: destinations retained; answers initially absent
```

The signer result replaces the all-zero form only when author, id, timestamp,
kind, tags and content are unchanged. A nonzero input Event bypasses signing.
Where a publication is in these steps is stored privately, so a restart resumes
signing or acceptance where it stopped. Accounts owns signer waiting,
validation, blocking work, cancellation and shutdown accounting.

## Event contribution

Every retained Publication contributes its Event to the common event level as
one `EventRecord` with trusted `Source::Local`. The contribution begins before
`publish` returns and lasts for the retained Publication's whole lifetime.
Signing, Events acceptance, signing or acceptance failure, relay answers,
terminal delivery and stop do not remove it.

The level applies ordinary Nostr rules without an origin exception. A queued
replacement can immediately displace an older coordinate winner, and a queued
NIP-09 deletion applies immediately. Signing changes the same id's signature;
it does not mint another result. If Events later retains a verified copy of the
same id, that Event body wins and its sources unite with `Source::Local` in the
same record.

## Routing and destinations

`PublishOptions` carries relay work already resolved by the facade. When relay
work is enabled, `on_relays` seeds the exact durable destination set and
`routing` decides whether Publications asks the shared `Routing` engine for a
retained Route. Each Route revision is a complete selected relay/filter level.
A routed Publication monotonically acquires its relay URLs:

```text
route says r1          -> durable destination r1
later route says r1,r2 -> r1 unchanged; add r2
later level omits r1   -> keep acquired r1
```

This is why fallback is not removed after a later ordinary route appears.
Acquired work is history, while the Route is current discovery state.

An unrouted Publication bypasses Routing, so its admitted destination set never
grows. A publish needs relay work and either an explicit relay or routing;
otherwise it returns `PublishError::NoDeliveryPath` before admission. After the
attempted id is allocated, the refusal has no Publication or
owner/store/signer/Event/route/relay/observer effect. A routed Publication may
start with no destination.

## Relay sends

A send starts only when both are true:

```text
Events has verified and accepted the exact real-signature event
             x
a durably acquired destination absent from the answer map
             |
             v
  fava.relays().relay(url).send(event)   (Publications holds the future)
             |
             v
  the relay's OK -> Publications records Accepted or Refused, with its message
```

Publications holds one send per unanswered destination. The first answer wins;
a later answer for that URL changes nothing, and an answered destination is
never sent again. Holding the send keeps that
relay connected; dropping it after the answer lets the connection close if
nothing else holds the relay.

`relay(url)` selects the pool's `(URL, None)` identity. The pool's construction
closure receives only the URL; required read accounts, when another caller has
one, are applied afterward and produce distinct retained relays. Publications'
ordinary send-only AUTH remains author-driven: on a relay without a required
account, a pending sender may supply its author as the AUTH identity.

The send settles only on the relay's `OK`. After a dropped connection, or when
no answer comes within the reply timeout, the relay writes the same event
again. The destination stays unanswered until the relay answers. A relay that
asks for AUTH is answered through the app's policy; if AUTH cannot be done as
the identity that connection requires, including a different policy choice or
signed account, no substitute AUTH is sent. The waiting send is refused with
the relay's message and that answer is recorded. See [relays](relays.md#send).

If recording the relay's answer fails in the store, the owner stops: every
later call that needs a write returns the store's failure, as
`PublishError::Failed`. It does not retry the write or pretend the relay
refused. A failed or shut-down owner drops its sends.

Restart resumes only unanswered destinations. Answered destinations are not sent
again. A destination whose answer was not recorded before a crash sends the same
event again.

## Storage, send and repost boundaries

The all-zero signature is an app-visible statement that signing remains, not a
valid Nostr signature. Events storage verifies id and signature before retaining
an accepted copy. Relay delivery starts only after that accepted result, so no
all-zero or otherwise invalid Event reaches `Relay::send`.

An `EventTarget` may reference any current `EventRecord`, including a local
all-zero one, for replies and ordinary tags. A NIP-18 repost must first convert
it to `RepostTarget`; that conversion verifies canonical id and signature.
Repost content therefore never embeds an all-zero or invalid Event.

## Terminality

For unrouted destinations, `is_terminal()` is true when the publication is
stopped, `error()` is set, or every exact destination has an answer after
Events acceptance.
`all_destinations_accepted()` is stricter and requires a non-empty set whose every
answer is Accepted. A routed Publication is not terminal because its retained
Route can still add a destination.

Dropping an app-facing Publication handle is observation release, not
cancellation. Durable intent and owner-held requests remain until their defined
ending or Publications shutdown.

## Persistence migration

The stored format keeps only destination URLs, relay answers, and each
publication's private step and error. The former per-destination delivery
record format does not decode, is never modified on failed open, and has no
legacy decoder. Old-binary compatibility is not promised.

## Ownership summary

| Owner | Responsibility |
|---|---|
| Accounts | wait for signer, sign the transient builder, validate result |
| Events | verify id/signature and store accepted events |
| Routing | stream selected relay/filter assignments |
| Publications | durable intent, acquired relays, the sends it holds, each relay's recorded answer |
| Relays | stable per-`(URL, required account)` execution, demand, EVENT writes and resends, AUTH, the relay's `OK` |
| Fava | construction, API delegation, composed shutdown only |
