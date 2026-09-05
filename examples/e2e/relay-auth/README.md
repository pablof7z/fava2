# Relay authentication: one policy, current Connection state

This illustrative app shape opens one explicit read and publishes through its one configured app relay. The relay rejects both with `auth-required:`, Fava invokes one app policy for that Connection, and the read and send resume after the relay accepts the NIP-42 response.

```rust
let notes = fava.subscribe(
    Query::events().kinds([1]).from([relay.clone()]),
);
let publication = fava
    .with_account(bob)
    .publish(EventBuilder::new(1).content("gm"))
    .await?;

render(
    notes.current(),
    publication.current(),
    fava.relay(relay.clone()).current(),
);
```

The policy is the app-owned decision and prompt boundary:

```rust
impl AuthenticationPolicy for AskUser {
    async fn decide(
        &self,
        challenge: AuthenticationChallenge,
    ) -> AuthenticationDecision {
        let account = challenge.required_account.unwrap_or(self.account);
        if ask_user(challenge.relay, challenge.text, account).await {
            AuthenticationDecision::Authenticate { account }
        } else {
            AuthenticationDecision::Decline
        }
    }
}
```

While `ask_user` waits, the Connection exposes `AuthenticationAttempt::Deciding` with the exact Connection-qualified challenge. Signing, answering and `AuthenticationAttempt::Ended` retain that same challenge. There is no `Defer` value, pending registry, authenticator handle or notification stream to replay. Returning from the policy future is the one answer. A present `required_account` is a constraint: the Connection is already bound to that account and cannot answer as another.

The successful wire sequence is:

```text
REQ and Bob's EVENT are sent on one unauthenticated Connection
→ CLOSED and OK false say auth-required
→ exact RelayRead and RelaySend wait on that Connection
→ one current challenge invokes the policy
→ Accounts signs kind 22242 as Bob
→ Relays sends AUTH on that Connection
→ matching OK true for the current Answering event id sets authenticated_as = Bob
→ Relays opens a fresh REQ and resends the same immutable event id
→ EOSE and the event's OK advance the original Subscription and Publication
```

`AUTH` is an ephemeral wire response, not a Publication or accepted Event. Neither `subscribe` nor `publish` knows NIP-42 or retries it.

A complete implementation must additionally prove concurrent account demand. If a read-only Connection is awaiting an unbound policy choice, Bob's later send cannot attach and bind it beneath that pending decision; Relays creates another physical Connection. Likewise, Bob's authenticated Connection cannot carry Alice's event. Fava deliberately supports one authenticated account per Connection even though NIP-42 permits several keys on one socket. This costs sockets and preserves account isolation.

It must also prove the signed-event account boundary. A valid Event signed by an author absent from Accounts is sent unchanged on its own author-bound Connection. If the relay blocks it on NIP-42, `required_account` names that author; the policy cannot substitute Alice, the always-decline path emits no `AUTH`, and only that exact delivery stops.

It must also prove challenge replacement and reset behavior. On an unbound Connection, a second `AUTH` after `Ended(Declined)` must create `Deciding { challenge: second }` while `authenticated_as` and `required_account` remain absent. Repeat with an accepted account and the first challenge ending as each of `Declined`, relay `Refused` and local `Failed`: the second challenge must replace `Ended`, retain the accepted account and ignore every completion launched for the first challenge because its expected challenge and phase are no longer current. `OK true` for the first AUTH event id changes nothing. A reset ends the physical Connection. The stable Relay view exposes the ended and replacement connection ids. Continuing semantic demand recreates wire work; stale `EOSE`, `CLOSED`, `OK`, policy and signer completions associated with the ended Connection change nothing.

The proof fails if the app coordinates retries, an Alice-authenticated Connection carries Bob's event, one global authentication value is stored on the Relay, an unsolicited challenge alone marks all work blocked, `restricted:` triggers another authentication attempt, or a replacement socket reuses the ended Connection identity.
