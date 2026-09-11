# Relays

`fava-relay` is one relay: its connection while something needs it, and the
NIP-01 verbs on it. `fava-relay-pools` keeps one `Relay` per URL. Apps get it
from `fava.relays()`.

## Holding a relay is the demand

```rust
let relay = fava.relays().relay("wss://relay.damus.io".parse()?);
```

- While a `Relay`, or anything made from it, is held, fava keeps that relay
  connected. It connects if needed and reconnects after a drop, waiting a
  little longer after each failed attempt, up to a few seconds.
- Things made from a relay: a REQ, a search, a notice stream, and a count or
  send that has not settled.
- Every handle for one URL shares one relay and one connection.
- When the last of them is dropped, the connection closes.

Say an app makes a REQ from a handle and then drops the handle. The relay
stays connected while the REQ is held.

`relay.connected()` is a live `bool`: true while the connection is open.

## REQ

```rust
use fava::ReqItem;

let mut req = relay.req([Filter::new().kind(Kind::TextNote).author(bob)]);
while let Some(item) = req.next().await {
    match item {
        ReqItem::Event(note) => {}     // already offered to the cache
        ReqItem::Eose => {}            // the relay sent what it had stored
        ReqItem::Closed(message) => {} // the relay closed the REQ; nothing follows
    }
}
```

`Req` is also a `futures_util::Stream`.

- Items come in the order the relay sent them.
- Each event is offered to the event cache before it is yielded. When the REQ
  yields note A, a reader of the cache already sees A.
- `Eose` comes only after every event sent before it was offered to the cache.
- Events with a bad id or signature, and events that do not match the filters,
  are neither stored nor yielded.
- An event already yielded on the current connection is not yielded again.
- A REQ does not report connection steps.

When the connection drops and comes back, the REQ is sent again. It yields
what the relay sends, including events it sends again, and a new `Eose`.

A relay may close a REQ with an `auth-required:` message. If fava can still
authenticate that connection, it does, sends the REQ again, and the REQ does
not yield `Closed`. Otherwise the REQ yields `Closed` with the relay's message.
See [authentication](#authentication) below.

## Sharing REQs

REQs on one relay share what is on the wire.

- **Same filters.** A new REQ joins the open one. It first yields the matching
  events that relay already sent, read from the cache. Then `Eose`, if it was
  already sent. Then whatever comes next.
- **More values in one set field** (`ids`, `authors`, `kinds` or a tag). The
  relay is asked only for the added values. Say a REQ for `ids: [A, B]` has
  sent `EOSE`, and a REQ for `ids: [A, B, C]` is made. The relay is asked only
  for C. The new REQ yields A and B, then C when it arrives, then `Eose`.
- **Merge after EOSE.** Some REQs on a connection differ only in one set
  field, and all have sent `EOSE`. The relay replaces them with one REQ for
  all their values, with `since` set to the time of the merge. Readers see no
  repeated events and no second `Eose`. So the number of REQs stays bounded by
  the number of filter shapes, not by the number of changes.

Only a single filter with no `limit`, `until` or search text grows or merges:
those fields change what the relay returns.

A REQ closes on the wire when its last reader is dropped.

## Search

`relay.search("nostr clients", filters)` is a REQ with NIP-50 search text on
each filter. It yields what the relay returns, even an event whose content
lacks the text. Which events answer a search is the relay's call.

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

The document is fetched the first time anyone asks for it. After that, every
new connection to that URL fetches it again: a reconnect after a drop, and a
new `Relay` made after the old one was dropped. There is no timer. If a later
fetch cannot reach the relay, the document already fetched stays. If the relay
now serves no document, the document is replaced with that reason. Holding the
document does not keep the relay connected. The pool keeps one document per
URL.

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

- **As whom.** On the shared connection, fava answers as the author of a send
  on it, if there is one and that author was not declined. Otherwise, if the
  connection has REQs or COUNTs open, the policy chooses the account. A
  connection that carries only sends never asks without an account. If the
  policy declines to choose, it is not asked that again on this connection; a
  later send can still authenticate the connection as its author.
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
  the relay's message: a REQ yields `Closed`, a COUNT gives `Err`, and a send
  is refused.
  - The policy declines an author, or signing as that author fails: only that
    author's waiting sends end. Waiting REQs and COUNTs keep waiting and
    authenticate on the next pass, as the account the policy picks for reads.
  - The policy declines to choose an account for reads: the waiting REQs and
    COUNTs end.
  - The relay answers `OK` false: everything waiting on that connection ends,
    and the connection answers no further challenge until it reconnects.

Say Alice's app holds a REQ for her private group on relay V, and V sends a
challenge. The policy picks Alice. Fava authenticates as Alice, then sends the
REQ again, and V now sends the group's events.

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
