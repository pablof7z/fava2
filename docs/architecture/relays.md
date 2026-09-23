# Relays

`fava-relay` is one relay: its connection while something needs it, and the
NIP-01 verbs on it. `fava-relay-pools` keeps one `Relay` per
`(URL, required read-authentication account)` pair. Apps get it from
`fava.relays()`.

## Stable relay identity and explicit demand

```rust
let relay = fava.relays().relay("wss://relay.damus.io".parse()?);
let connection = relay.connect();
```

- Merely holding, cloning, or observing a `Relay` creates no WebSocket demand.
- A `RelayConnection`, or a live REQ, notice stream, count, or send, keeps that
  relay connected. It connects if needed and reconnects after a drop, waiting a
  little longer after each failed attempt, up to a few seconds.
- Things made from a relay: a REQ, a notice stream, and a count or send that
  has not settled.
- Every request for the same `(URL, required account)` pair shares one relay
  and one connection. Different accounts, including `None` versus an account,
  have distinct relays and connections. The pool's construction closure still
  receives only the URL; the pool applies the required account afterward.
- When the final demand is dropped, only that relay's connection closes. Its
  stable identity, connected observation, and NIP-11 observation remain.

Say an app makes a REQ from a handle and then drops the handle. The relay stays
connected while the REQ is held. Keeping only the handle does not reconnect it.

`relay.connected()` is a live `bool`: true while the connection is open.

## REQ

```rust
use fava::ReqState;

let req = relay.req([Filter::new().kind(Kind::TextNote).author(bob)]);
let mut state = req.state(); // Live<ReqState>, readable at any moment
match *state.snapshot() {
    ReqState::WaitingRelay => {} // not written on the relay's current connection
    ReqState::Asked => {}        // written; not every held subscription has EOSEd
    ReqState::Eosed => {}        // every held subscription has sent EOSE
    ReqState::Closed(ref message) => {} // the relay closed it; terminal
}
state.changed().await?; // wakes whenever the state changes
```

A REQ fava writes is a *relay subscription* under one id. Events arrive through
the event cache, not through the REQ. Each event the relay sends on a relay
subscription is offered to the event cache once, however many REQs hold that
relay subscription. The REQ itself reports what the relay answered only as its
current [`Req::state()`](#req), never as events.

Inbound events are offered directly through
`Events::accept(events, Source::Relay(url))`. One relay pipeline preserves frame order,
collects up to `MAX_BATCH` currently queued events, and waits for that batch's
acceptance before advancing to EOSE/CLOSED. `MAX_BATCH` is 30, derived from the
recorded single-accept baseline; batching policy has no other relay-facing API.

- `Eosed` reads true only after every event sent before it was offered to the
  cache.
- `Closed` is terminal: the state never changes again, and the REQ holds no
  relay subscription after it.
- The state does not report connection steps.

The relay owns this state, deriving it from the relay subscriptions the REQ
holds and the connection they are written on; learning it never requires
having watched the transition, since a reader that arrives late reads the same
truth.

When the connection drops and comes back, the relay subscription is sent again
exactly as it was written; it is never replaced or rewritten. Between the drop
and the rewrite, the REQ's state reads `WaitingRelay`, not `Asked`.

A relay may close a relay subscription with an `auth-required:` message. If
fava can still authenticate that connection, it does, sends the relay
subscription again, and the REQ's state does not read `Closed`. Otherwise the
REQ's state reads `Closed` with the relay's message. See
[authentication](#authentication) below.

## Sharing REQs

REQs on one relay share its open relay subscriptions by reference.

When a new REQ is made, fava compares its filters against the relay's open
relay subscriptions. The comparison uses exactly one set field (`ids`,
`authors`, `kinds`, or a single-letter tag), with every other field equal:

- **Same filters.** The new REQ references the open relay subscription. Its
  state reads `Eosed` as soon as the relay subscription has sent `EOSE`.
- **Open subscription covers a subset of values in one set field.** Fava
  references the open relay subscription and sends a new relay subscription
  only for the values not yet covered. Say open relay subscriptions for
  `ids: [A, B]` and `ids: [C]` exist, and a REQ for `ids: [B, C, D]` is
  made. The relay is asked only for D.
- **No coverage.** A new relay subscription is written for the full filter.

A relay subscription with `limit` covers only an equal filter.

**Debounce (5 ms per relay).** New relay subscriptions are held pending for
up to 5 ms before being written. While pending, a new filter that equals a
pending one except for one set field's values is folded in, so one UI change
typically produces one REQ frame instead of many.

**A sent relay subscription is never replaced.** After a reconnect or a
successful AUTH, each relay subscription is sent again exactly as it was
written.

**CLOSE.** A relay subscription is CLOSEd on the wire when its last
referencing REQ is dropped. A relay subscription never sent is removed without
being written.

## Count

```rust
let answer = relay.count([Filter::new().kind(Kind::Reaction).event(x)]).await;
// Ok(Count { count: 12, approximate: false })
```

- The relay's `CLOSED` gives `Err(message)`.
- If the connection drops first, the COUNT is sent again on the next
  connection.
- If no answer comes within the reply timeout (30 s by default), it gives
  `Err("no answer")`. A relay without NIP-45 may never answer.

## Send

```rust
match relay.send(signed_note).await {
    Some(Sent::Accepted { message }) => {}
    Some(Sent::Refused { message }) => {} // e.g. "blocked: spam"
    None => {}                            // fava shut down first
}
```

A send settles only on the relay's `OK`.

- The connection dies after the EVENT was written: the send stays open, and
  the EVENT is written again when the relay reconnects.
- No answer within the reply timeout: the EVENT is written again.
- The relay answers `auth-required:`: fava authenticates as the event's
  author and sends it again (see [authentication](#authentication)). If the
  policy declines, signing fails, or the relay rejects the AUTH, the send is
  refused with the relay's message.

Dropping the send's future stops it.

## NIP-11 document

`relay.nip11()` is a live `Option<Result<RelayDocument, String>>`:

- `None` while it is first fetched;
- `Some(Ok(document))`: the JSON as sent, and `self_key`, the relay's `self`
  public key when it parses;
- `Some(Err(reason))`: why there is no document, including a relay that
  serves none.

The document is fetched without creating WebSocket demand the first time anyone
asks for it. After that, every
new connection to that URL fetches it again: a reconnect after a drop, and a
new connection made by retained demand. There is no timer. If a later
fetch cannot reach the relay, the document already fetched stays. If the relay
now serves no document, the document is replaced with that reason. Holding the
document does not keep the relay connected. The stable `Relay` keeps one
document observation for its `(URL, required account)` identity.

Say a relay's document names key A. The relay changes its `self` key to B, and
the connection drops and comes back. The document now shows B.

## Notices

`relay.notices()` streams the text of each `NOTICE` the relay sends from then
on. A `NOTICE`, or a message of a type fava does not handle (such as NIP-77
`NEG-MSG`), leaves the connection and its REQs open. A message fava cannot
parse ends the connection, and fava reconnects.

## Authentication

`Fava::new` declines every AUTH challenge.
`Fava::with_transport_and_authentication` takes an `AuthenticationPolicy` and
signs AUTH events through Accounts. The AUTH event is never stored or
published. See also [authentication](authentication.md).

A relay's challenge is answered as soon as the policy agrees, not only after
the relay refuses something. Some relays (Verse, for private groups) quietly
leave events out for a connection that has not authenticated, without saying
`auth-required:`.

- **As whom.** A required-account Main answers only as that account; a
  pending send from another author cannot substitute. Without a required
  account, an undeclined pending sender still supplies ordinary send-only
  AUTH. Only when neither supplies an identity and REQs or COUNTs are open
  does the policy choose freely. A policy or signed AUTH naming a different
  required account fails like a decline and writes no AUTH frame.
- **Waiting for `OK`.** Fava writes `AUTH` and waits for the relay's `OK` for
  that AUTH event. Writing it is not success.
- **After success.** Every open REQ on the connection is sent again, because
  its earlier answer may have left out what only an authenticated connection
  may see. A REQ does not yield an event twice, or a second `Eose`. COUNTs and
  sends that waited for AUTH are sent again. A later challenge on that
  connection is not answered: it is already authenticated.
- **A send refused with `auth-required:`.** If the shared connection has a
  challenge and no identity yet, or is authenticating as this send's author,
  fava authenticates it as the author and sends again. A send by a different
  author gets its own connection, which authenticates as that author. So a
  relay has one connection, plus one for each additional author a send must
  authenticate as.
- **A declined author.** If the policy declines an author, or signing as that
  author fails, that author's sends to this relay are refused with the relay's
  `auth-required:` message. They do not move to another connection, and the
  policy is not asked about that author again until the relay reconnects. The
  decline covers only that author: the shared connection can still
  authenticate for its REQs or as another author. On an author's own
  connection, a decline leaves that connection unauthenticated until it
  reconnects.
- **A new challenge.** A new challenge replaces the one being answered. An
  AUTH being prepared or already sent for the old challenge is dropped, and
  the new challenge is answered.
- **When AUTH fails.** What ends depends on what failed. Each ending carries
  the relay's message: a REQ's state reads `Closed`, a COUNT gives `Err`, and
  a send is refused.
  - The policy declines an author, or signing as that author fails: only that
    author's waiting sends end. Waiting REQs and COUNTs keep waiting and
    authenticate on the next pass, as the account the policy picks for reads.
  - Required-account policy decline, substitution, or signing failure: only
    REQs and COUNTs actually refused with `auth-required:` end. Unrefused open
    REQs stay open; another account is never substituted.
  - Without a required account, the policy declining to choose an account for
    reads ends the waiting REQs and COUNTs.
  - The relay answers `OK` false: everything waiting on that connection ends,
    and the connection answers no further challenge until it reconnects.

Say Alice's app holds a REQ on V's connection requiring Alice, and V sends a
challenge. The policy and signer must produce Alice's AUTH. Fava authenticates
as Alice, then sends the REQ again, and V now sends the group's events.

## Frames and transport

`fava-relay` owns the frames (`InboundFrame`, `OutboundFrame`), their JSON
codec (`encode`, `decode`) and the `Transport` contract. `decode` gives
`Ok(None)` for a message type fava does not handle.
`fava-transport-websocket` implements `Transport` and depends on `fava-relay`.

## Shutdown

`fava.shutdown()` shuts the pool down. Every REQ ends, pending counts give
`Err("fava shut down")`, and pending sends give `None`. The returned future
finishes when every relay task has stopped.

## Does not own

- the event cache: relays store into [Events](events.md);
- which relays to ask: [routing](routing.md) and
  [subscriptions](subscriptions.md) choose;
- publication state: [Publications](publications.md) records each send's
  answer.
