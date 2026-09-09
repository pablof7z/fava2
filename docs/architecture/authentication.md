# Authentication

Relays handles NIP-42 challenges inside the autonomous operation that received them. The app supplies the consent policy, Accounts supplies signing access, and neither owner receives socket or query internals.

## Public boundary

```rust,ignore
pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub text: String,
    pub attempt: u64,
    pub required_account: Option<PublicKey>,
}

pub enum AuthenticationDecision {
    Authenticate { account: PublicKey },
    Decline,
}

pub trait AuthenticationPolicy: Send + Sync {
    fn decide(&self, challenge: AuthenticationChallenge)
        -> AuthenticationDecisionFuture;
}
```

The default production assembly uses `Decline`. An application that supports authentication injects its policy through `Fava::with_transport_and_authentication`. The decision future may await user consent; there is no second answer registry or polling loop.

For a read, `required_account` is absent. For a send, it is the exact author of the already signed event, and the policy may not select another account. The Accounts-backed signer watches signer availability for that account and wakes when it changes. Temporary unavailability is not sampled on a timer.

Relays validates that the result is a signed kind 22242 event with the exact relay and challenge tags, records that event ID as the current expected acknowledgement, and only then hands its `AUTH` frame to the transport. The identity is therefore known before the frame can receive a reply; correctness does not depend on task scheduling, write-notification order, or network round-trip timing. Completing the socket write is not relay acceptance: Relays waits for an `OK` naming that exact current AUTH event. An older challenge's `OK` is ignored, and a negative current `OK` is exposed as remote authentication refusal rather than collapsed into local policy/signing failure. The event is not published, persisted as an app intention, or passed through ordinary Events acceptance.

Policy decisions, signing, socket writes, and acknowledgement waits happen outside owner locks. The operation continues receiving relay frames while policy or signing is pending: a newer challenge replaces the pending work and its expected acknowledgement, and a disconnect, release, owner drop, shutdown, or attempt replacement cancels its relevance. If the relay closes a REQ or rejects an EVENT as authentication-required while allowed signing or acknowledgement is pending, the operation remains in authentication negotiation. Only a positive matching AUTH `OK` resends that retained REQ or exact signed EVENT; the resumed socket write returns the operation to receiving/reply-waiting and is still not protocol acceptance. Late signatures and superseded acknowledgements cannot authorize newer work. A declined, incompatible, invalid, or locally failed response ends only that exact relay operation with a local authentication reason; unrelated operations continue.

This boundary does not define sessions, remember consent, choose a global identity, change signer admission, or decide Publication completion/retirement.
