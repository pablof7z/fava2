# Authentication
A NIP-42 challenge becomes current Connection state; one app policy decides whether and as whom to answer, and exact wire work waits on that state without learning the protocol.
Authentication is not another owner. Relays owns the state and wire exchange, Accounts owns signer attachment and availability, and the app owns the decision.


## What triggers it
A relay may send `AUTH` on any live Connection. It may also answer an event with `OK false` or close a `REQ` with an `auth-required:` reason. Authentication therefore applies equally to reads and sends. A `restricted:` refusal after authentication is authorization, not another challenge; that exact wire work ends without clearing the Connection's authenticated account.
The challenge identifies one physical Connection. Relays records it before invoking policy, so `Relay.current()` immediately exposes what is being decided. Any later challenge on that open Connection replaces the current attempt, including `Ended`, without clearing accepted authentication. A policy or signer result for an ended Connection or superseded challenge cannot advance the newer one.
An unsolicited challenge may be answered even when no wire work has yet been refused. It does not itself prove that every operation on the relay requires authentication. A `REQ` or `EVENT` becomes blocked only when its own wire result requires authentication or when it was explicitly waiting for an authenticated connection. The current architecture does not implement NIP-67: an `auth` hint appended to `EOSE` is ignored, does not block the live request and does not cause it to be recreated after successful authentication.


## App policy
One policy is supplied when Fava is assembled:
```rust
// Illustrative only.
pub trait AuthenticationPolicy: Send + Sync {
    async fn decide(
        &self,
        challenge: AuthenticationChallenge,
    ) -> AuthenticationDecision;
}
pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub connection: ConnectionId,
    pub text: String,
    pub required_account: Option<PublicKey>,
}
pub enum AuthenticationDecision {
    Authenticate { account: PublicKey },
    Decline,
}
```
The policy is asked once per current challenge occasion. It decides both whether to authenticate and which account should sign. `AuthenticationChallenge.required_account` copies `ConnectionState.required_account` when the challenge arrives. An unbound Connection therefore produces `None` in that immutable challenge even if the accepted policy choice subsequently binds the live Connection. When the captured value is present, `Authenticate` must name that account; a challenge cannot move to another socket and this Connection cannot change accounts. When it is absent, the policy may choose any known account. Accepting that choice atomically sets the Connection's requirement while its attempt enters `Signing`. It serves reads and sends; there is no query policy, publication policy or remembered approval hidden in Relays.

A send created from an already signed `Event` may bind the Connection to an author absent from Accounts. That does not create an Account or grant signing ability. The policy may decline or await the app attaching a signer for that exact `required_account`; it cannot answer as another known account. A relay that accepts the unauthenticated send never needs this signer, so its absence is not a Publication refusal.

The asynchronous decision is the deferral primitive. A policy that can answer immediately does so. A policy that needs to show a prompt may await the person's answer while the Connection remains `Deciding`. Fava needs no second authenticator object, pending-request registry, broadcast stream or `Defer` plus later-answer API.
Different Connections decide concurrently. One person's unanswered prompt cannot delay a challenge on another connection. While an unbound Connection is `Deciding`, authored send demand cannot attach to it: the pending policy still owns the choice of account, so changing the binding underneath that decision would admit two answers. Relays uses or creates another Connection for the send. There is no authentication timeout: an undecided person is not a refusal. Ending the Connection or replacing its challenge cancels the relevance of its decision; a late result has no current transition to perform.
Omitting a policy selects the always-decline policy. Fava does not authenticate, and work the relay refuses for that reason ends as authentication declined instead of remaining in an invented retry loop.

## Connection state
Authentication keeps what the relay has accepted separate from the current challenge attempt:
```rust
// Illustrative only.
pub struct AuthenticationState {
    pub authenticated_as: Option<PublicKey>,
    pub attempt: AuthenticationAttempt,
}
pub enum AuthenticationAttempt {
    NoChallenge,
    Deciding { challenge: AuthenticationChallenge },
    Signing {
        challenge: AuthenticationChallenge,
        account: PublicKey,
    },
    Answering {
        challenge: AuthenticationChallenge,
        account: PublicKey,
        event_id: EventId,
    },
    Ended(AuthenticationEnd),
}
pub enum AuthenticationEnd {
    Declined { challenge: AuthenticationChallenge },
    Refused {
        challenge: AuthenticationChallenge,
        message: String,
    },
    Failed {
        challenge: AuthenticationChallenge,
        reason: String,
    },
}
```
`authenticated_as` changes only when the current attempt is `Answering` and the relay returns `OK true` on that Connection for the exact kind `22242` event id in that attempt. `NoChallenge` means no challenge occasion is current, independently of whether `authenticated_as` is present. `Deciding` means the policy has not answered. `Signing` means the chosen account's signer has not answered. `Answering` means the signed response was handed off and its `OK` is outstanding. Every active and ended phase retains the exact Connection-qualified challenge. `Declined` is the app's decision, `Refused` is the relay's answer, and `Failed` is a local inability to produce or hand off the response. `Ended` closes one challenge occasion but remains replaceable by a later challenge on the same open Connection. These facts never collapse into one “auth failed” flag.
Authentication is valid only for the physical Connection on which the relay accepted it. When that socket ends, its Connection and authentication end together. Reconnecting creates another Connection with no authenticated account; the stable Relay view exposes the replacement and reset reason.
`ConnectionState.required_account` owns the socket's public-key compatibility constraint. An authored send or an accepted unbound policy choice may set it once; it never changes on that physical Connection. `AuthenticationState.authenticated_as` is separate relay-accepted state and, when present, equals the requirement. Thus an authenticated Connection cannot become authenticated as a different account in place. If current work requires another account, Relays uses or creates another Connection before that work can provoke a challenge. Authentication state is not part of Connection identity, and changing it never rewrites an existing identity.
The challenge keeps the requirement captured on arrival. For an initially unbound challenge, choosing Alice changes the Connection level to `required_account: Some(Alice)` while the challenge retained through `Signing`, `Answering` or an ending remains `required_account: None`. This is provenance, not disagreement between two mutable owners.
NIP-42 permits authenticating several public keys on one connection, and NIP-01 recommends one WebSocket per relay. Fava deliberately supports less: one authenticated account per Connection. This keeps Alice and Bob isolated and makes `authenticated_as` one fact instead of a mutable set. The cost is another socket; if a relay refuses it, Bob's work cannot silently fall back to Alice's authenticated Connection.


## Signing and wire shape
The NIP-42 response body is a signed kind `22242` event with the exact `challenge` and `relay` tags required by NIP-42. It uses the same Accounts signing boundary as every other signing need. Relays then sends that signed body in the NIP-01 `AUTH` message.
This is not a Publication. It is neither a durable app intention nor an accepted Event, it creates no pending projection, it is not routed, and it does not enter ordinary event queries. Reusing the event builder and signing primitive does not mean sending the wrong `EVENT` envelope or creating a second publish path.


## Waiting work
```text
relay requires authentication for one REQ or EVENT
→ that exact RelayRead or RelaySend waits on its Connection
→ policy decision remains current Connection state
policy chooses an account
→ Accounts signs the kind 22242 response when its signer is available
→ Relays sends AUTH on the challenged connection
→ matching OK true arrives for the current Answering event id
→ authenticated_as becomes current and the attempt becomes NoChallenge
→ compatible waiting work is recreated and proceeds
policy declines, relay refuses AUTH, or answering fails locally
→ AuthenticationAttempt::Ended preserves the exact AuthenticationEnd and challenge
→ exact wire work blocked by this occasion ends with the same AuthenticationEnd
→ unrelated work and other Connections continue
```
Subscriptions and Publications never implement NIP-42 and never retry it. They retain their own semantic intention while Relays owns whether current wire work is waiting, active or ended. A `CLOSED` or `OK false` carrying `auth-required:` is not yet recorded as the relay's final refusal: it moves only that exact work to `WaitingForAuthentication`, which retains the Connection-qualified request or event attempt and the relay's exact message. An authentication end retains that triggering answer plus whether the app declined, the relay refused AUTH, or answering failed locally. It is not rewritten as a connection failure, empty query result or rejected Publication. A later `restricted:` result after accepted authentication is the relay's final answer for the recreated work, not another authentication ending.
A `REQ` blocked for authentication is recreated with a new wire id after acceptance; a running request is never edited. An event blocked for authentication may be sent again with the same event id after acceptance. If authentication instead ends, that wire work remains stopped for the current semantic demand; connection replacement does not silently retry the decision. Neither path needs polling: the Connection transition wakes Relays, which rereads current semantic demand.


## Reset and stale results
Relays records the expected `AuthenticationChallenge` and phase when it starts each policy, signing or handoff effect. A completion changes state only while that same challenge and phase remain current on the same Connection; the returned policy or signer value need not repeat the challenge. An `OK` additionally must name the event id in the current `Answering` attempt. After reset:
- the old authentication proof is gone;
- old policy and signer results cannot send on the replacement socket;
- old `EOSE`, `CLOSED` and `OK` results cannot settle replacement wire work;
- unfinished work interrupted by socket loss may open another Connection and ask again;
- work already stopped by an `AuthenticationEnd` remains stopped for that semantic demand.
These are concurrency rules, not app-facing challenge tokens. The app sees stable Relay identity, exact current Connections and change signals.


## E2E falsifiers
One real relay fixture must prove both paths:
```text
one unauthenticated connection carries a REQ and Bob's EVENT
→ its current required_account is Bob while authenticated_as remains absent
→ relay challenges once and refuses both as auth-required
→ one policy occasion chooses Bob
→ one valid AUTH frame is accepted
→ a fresh REQ and the same event id proceed
→ no Subscription or Publication code handles the challenge
```
A second fixture must prove challenge replacement:
```text
one challenge leaves its policy decision pending
→ its unbound Connection and challenge both expose required_account: None
→ a later AUTH on the same open Connection becomes the current challenge
→ the first decision returns late and changes nothing
→ the second challenge alone can advance to signing or an exact ending
an unbound first challenge ends as Declined { challenge: first }
→ the relay sends a second AUTH on that same open Connection
→ Ended is replaced by Deciding { challenge: second }
→ Connection.required_account, authenticated_as and challenge.required_account remain None
an unbound challenge's current policy chooses Alice
→ Connection.required_account becomes Alice while that exact challenge.required_account remains None
repeat with authenticated_as already set and the first challenge ending as each of:
  Declined { challenge: first }
  Refused { challenge: first, message }
  Failed { challenge: first, reason }
→ the relay sends a second AUTH on that same open Connection
→ Ended is replaced by Deciding { challenge: second }
→ authenticated_as retains its prior account
→ Connection.required_account equals that account and never changes
→ every completion launched for the first challenge is ignored because its expected challenge and phase are no longer current
→ OK true for the first AUTH event id changes nothing
```
A third fixture must prove account isolation:
```text
an unbound read-only Connection receives a challenge and its policy answer waits
→ Bob's later send does not bind that Connection beneath the pending choice
→ its current required_account remains None
→ Bob gets a distinct Connection
→ the first policy may still choose Alice without capturing Bob's work
Alice and Bob then publish concurrently to the same auth-required relay
→ Alice's authenticated Connection never carries Bob's event
→ resetting Alice ends only Alice's Connection and creates a distinct replacement
→ stale Alice EOSE, OK or policy results change neither Bob nor replacement Alice work
```
The design fails if `subscribe` or `publish` polls, one global authenticated account is copied onto the Relay, an Alice-authenticated Connection carries Bob's send, a replacement socket reuses the ended Connection identity, a challenge is known only because an app once saw a notification, or an AUTH response enters Publications or Events.
