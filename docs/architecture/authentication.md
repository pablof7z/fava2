# Authentication

A relay can ask a connection to prove who it is (NIP-42). `fava-relay` answers
inside the connection that received the challenge. The app supplies one
policy that decides each challenge, and Accounts signs. No REQ, COUNT or send
handles AUTH itself.

## Public boundary

```rust,ignore
pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub text: String,                    // the challenge
    pub attempt: u64,                    // this connection's session number, from 1
    pub required_account: Option<PublicKey>,
}

pub enum AuthenticationDecision {
    Authenticate { account: PublicKey },
    Decline,
}

pub trait AuthenticationPolicy: Send + Sync {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture;
}
```

`Fava::new` uses `Decline`. An app that supports AUTH passes its policy to
`Fava::with_transport_and_authentication`, and AUTH events are then signed
through Accounts. The decision future may wait for the user to consent; there
is no second answer registry and no polling.

## Connections

The relay pool identifies a read relay by `(URL, required account)`. Requests
for the same pair share one relay and its main connection. Different accounts,
including `None` versus an account, receive different relays and connections.
The pool's construction closure still receives only the URL; the pool applies
the required account to the resulting relay.

A relay's main connection carries every REQ and COUNT, and every send until a
send needs another identity. A required-account main connection authenticates
only as that account. Without a required account, a pending send's author can
still supply ordinary send-only AUTH. When the relay refuses a send with
`auth-required:` and Main cannot authenticate as its author, the author's
sends move to a connection of their own, which authenticates as that author
and closes when it has no sends left.

## When a challenge is answered

A relay's challenge is answered as soon as the policy agrees, not only after
the relay refuses something. Some relays (Verse, for private groups) quietly
leave events out for a connection that has not authenticated, without saying
`auth-required:`.

- **As whom.** On Main, a relay configured with a required account answers as
  that account, even while a send from another author is pending. Without a
  required account, an undeclined pending sender supplies its author; this is
  ordinary send-only AUTH. Only when neither supplies an identity and REQs or
  COUNTs are open does the policy choose freely. An author's own connection
  requires that author. A policy choice for another required account, or a
  signed AUTH whose author differs from the requested account, fails as if the
  policy had declined; no AUTH frame from that attempt is written.
- **A declined choice.** If the policy declines with no required account, it
  is not asked that again on this connection. A later send can still
  authenticate the connection as its author.
- **A declined or unsigned author.** If the policy declines an author, or
  signing as that author fails, that author's sends on this relay are refused
  with the relay's `auth-required:` message. They are not moved to another
  connection, and the policy is not asked about that author again until the
  relay reconnects. The decline covers only that author. The relay's
  connection stays unauthenticated and can still authenticate for its REQs or
  as another author. On an author's own connection, a decline leaves that
  connection failed until it reconnects.
- **A declined or unsigned required read account.** If policy declines, names
  another account, or signing cannot produce the required account's AUTH,
  only REQs and COUNTs actually refused with `auth-required:` end with the
  relay's message. An open REQ that was not refused stays open. Fava never
  substitutes a pending sender or another policy account to keep the refused
  read work alive.
- **A new challenge.** A new challenge from the relay replaces the one being
  answered. An AUTH being prepared or already sent for the old challenge is
  dropped, and the new challenge is answered. An `OK` for the old AUTH event
  settles nothing.
- **After success or rejection.** Once a connection has authenticated, or the
  relay answered its AUTH with `OK` false, it does not answer another
  challenge until it reconnects. An author's own connection whose author was
  declined does not either.

The account's signer may be unavailable. Accounts' `wait_and_sign` waits for
it to become available, without a timer, while the connection keeps receiving
frames.

## The exchange

1. Fava checks the signed event: kind 22242, signed by the chosen account,
   with a valid id and signature, and with `relay` and `challenge` tags that
   match exactly.
2. It records that event's id as the AUTH it expects an answer for, then
   writes the `AUTH` frame. Writing it is not success.
3. It waits for the relay's `OK` naming that event.
   - `OK` true: the connection is authenticated as that account. Every open
     REQ is sent again, because its earlier answer may have left out what only
     an authenticated connection may see. COUNTs and sends that waited for
     AUTH are sent again.
   - `OK` false: the AUTH failed. Everything waiting on that connection ends
     with the relay's message.

The AUTH event is not published, not stored as a publication, and not offered
to Events.

## What waits, and how it ends

- A REQ closed with `auth-required:` waits if the connection can still
  authenticate. Then it is sent again and does not yield `Closed`. Otherwise
  it yields `Closed` with the relay's message. Failure to authenticate a
  required read account ends only the REQs actually waiting on that failure;
  an unrefused REQ remains open. On a relay without a required account, a
  decline for a send's author does not end a waiting REQ: it can authenticate
  on the next pass as the account the policy picks for reads.
- A COUNT closed with `auth-required:` waits the same way, and ends the same
  way with `Err(message)`.
- A send refused with `auth-required:` waits on the relay's connection if that
  connection has a challenge and no identity yet, or is authenticating as the
  send's author. Otherwise it moves to its author's own connection, unless
  that author was declined (see above). If AUTH cannot be done as its author,
  the send is refused with the relay's message, and Publications records
  `Refused`.

Sends are written again until the relay answers: after a dropped connection,
and when no answer comes within the reply timeout. A send settles only on the
relay's `OK`.

## Examples

Alice's app holds a REQ on V's connection requiring Alice. V sends a
challenge. The policy and signer must produce Alice's AUTH; Bob or a pending
send from Carol cannot substitute. Fava authenticates as Alice, sends the REQ
again, and V now sends the group's events.

Bob publishes to V while the connection is authenticated as Alice. V refuses
Bob's note with `auth-required:`. Fava opens a second connection to V, answers
its challenge as Bob, and sends the note there.

Carol's policy declines to authenticate as Carol. V refuses her note with
`auth-required: members only`. The send is refused with that message, and her
later sends to V are refused the same way until V reconnects. Alice's REQ on
the same connection can still authenticate as Alice when the policy agrees.

## Does not own

Sessions, remembered consent, a global identity, signer admission, and whether
a Publication is finished. The policy decides each challenge; Publications
records each relay's answer.
