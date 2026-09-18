# Publications

A Publication is one durable intention to deliver one exact Nostr event. The
`fava-publications` crate owns that intention from admission through signing,
local Events acceptance, route acquisition, relay sends, and each relay's answer.
`fava` does not advance or translate this work.

## Owned state

```text
PublicationId
author
complete EventBuilder | exact signed Event
the signed event, once it exists
the error, if signing or the event failed
monotonic set of destination relay URLs
whether routing may add destinations
map of relay URLs that answered to their exact `Sent` answer
whether it still shows as unsigned
```

A caller reads three things from `PublicationState`: `event()`, the signed
event once it exists; `error()`, a `PublicationError` if signing failed or
Events refused or could not store the event; `destinations()`; and `answers()`.
A destination absent from the answer map is unanswered. A present answer is
`Accepted { message }` or `Refused { message }`, preserving the relay's exact
message.

The publication ID is not the event ID. Router identity and destination reasons
are not publication state.

## Admission, signing and acceptance

One store transaction admits the complete intent. `Committed` makes it visible;
`Aborted` proves it absent; `Indeterminate` fails the owner until the store is
reopened because the intent may or may not exist.

Admission sets the builder's `created_at` from the Events clock when the app
left it empty, before storing it. The event id is therefore known before
signing, stays the same once signed, and survives a restart: a recovered
builder signs to the same event.

```text
EventBuilder                       event() = None, error() = None
       |
       | Accounts::wait_and_sign(exact builder, fixed author)
       +---- rejection/wrong result ------> error() = Signing(message)
       v
signed event                       event() = Some
       |
       | Events::accept(exact signed event)
       +---- bad id/signature ------------> error() = Event(message)
       +---- storage failure -------------> error() = Event(message)
       v
accepted: destinations retained; answers initially absent
```

An already signed Event starts with `event()` set, waiting for Events. Where
each publication is in these steps is stored privately, so a restart resumes
signing or acceptance where it stopped. Publications retains the Accounts
signing request; Accounts owns signer waiting, validation, blocking work,
cancellation, and shutdown accounting. A recovered unsigned Publication starts
another request for its stored author without an app nudge.

Events remains the sole accepted-event owner. After Events commits, Publications
removes the publication from `unsigned()`. Its durable destinations already
exist; no per-destination event id or waiting record is created.

## Unsigned publications

`Publications::unsigned()` is a live map from event id to `UnsignedEvent`. It
holds each publication that Events has not accepted yet and whose signing or
acceptance has not failed, with its final id. Subscriptions lay it over the
event cache and show each entry as `Match::Unsigned(id, event)`.

- Alice publishes a note while her signer is offline. A subscription to her
  notes shows it at once, unsigned, with its event id.
- Once it is signed and Events accepts it, the subscription shows the signed
  note with the same id. Events accepts before Publications removes the entry,
  so the subscription briefly holds both; the signed event wins on the same id.
  The app sees no removal in between.
- If signing fails, or Events refuses or cannot store the signed event, the
  entry leaves `unsigned()` and the subscription yields its removal.
- An unsigned replaceable event, such as a new contact list, hides the stored
  version it would replace, in that subscription only.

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
Events has accepted the exact event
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

## Terminality

For unrouted destinations, `is_terminal()` is true when `error()` is set or
every exact destination has an answer.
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
| Accounts | wait for signer, sign exact unsigned event, validate result |
| Events | validate and store accepted events |
| Routing | stream selected relay/filter assignments |
| Publications | durable intent, acquired relays, the sends it holds, each relay's recorded answer |
| Relays | stable per-`(URL, required account)` execution, demand, EVENT writes and resends, AUTH, the relay's `OK` |
| Fava | construction, API delegation, composed shutdown only |
