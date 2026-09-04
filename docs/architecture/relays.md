# Relays

Relays own the live relationship between Fava and each Nostr relay.

## Owned state

- stable connection identities;
- the relay belonging to each connection;
- connectivity;
- authentication progress and authenticated account;
- connection resets;
- active `REQ` ids and their normalized filters;
- sent events awaiting `OK`;
- protocol failures reported by the relay or socket.

A connection keeps its identity while connectivity and authentication change. This deliberately rejects identifying a connection by its current authenticated account: authentication is mutable state, not identity.

## State machines

```text
connectivity:
disconnected → connecting → connected

 authentication:
unauthenticated → requested → authenticating → authenticated(account)
                                         └──→ rejected
```

Connectivity says only whether the socket is connected. It never implies authentication.

## Semantic demand and wire work

Subscriptions owns semantic read demand. Publications owns semantic send demand, produced only for the current Events-accepted signed event paired with destinations already committed to its durable ledger. Relays alone translates those demands into `REQ`, `CLOSE`, `EVENT` and `AUTH` wire work.

Routing produces relay choices and supporting read descriptions, never semantic or wire demand. A supporting description becomes read demand only through Subscriptions. A newly routed publication relay first becomes a committed Publications destination, and an `EVENT` send exists only after Events has accepted the signed candidate and Publications has consumed that result. This preserves the delivery obligation across a crash, prevents transient route revisions from erasing it and makes an unaccepted send unrepresentable.

Equivalent normalized reads on one relay share one `REQ`. Removing one subscription removes only its demand; shared work remains until nobody needs it.

A running REQ cannot be edited. Added coverage may open another REQ. Events no longer wanted by a particular Subscription may still arrive through shared work and are filtered from that Subscription.

An inbound `EVENT` carries a wire subscription id, but that id is not semantic ownership. Relays passes the event and serving relay into the single Events acceptance operation. Once Events commits it, Subscriptions matches that accepted truth against every active query. The wire id remains relevant only to request coverage and `EOSE`.

## Authentication

A relay challenge changes authentication state and invokes the app's chosen policy. The policy answers for that relay and occasion, including which account authenticates when authentication is allowed.

The read or publication that encountered the challenge waits on connection state. It does not implement NIP-42 or retry the operation itself.

Refusing authentication ends only the work that required it. It is not a relay-wide failure.

## Routing

Relays does not decide where a query or publication should go. It receives semantic read demand from Subscriptions and signed send demand from Publications, including why each relay is wanted, and owns translating that demand into current connection and wire state.

[Routing](routing.md) contributes the relay choices consumed by Subscriptions and Publications. Keeping choices separate from demand prevents socket and authentication state from learning outbox, hint or application policy.

## App-facing shape

```rust
// Illustrative only.
let relay = fava.relay("wss://relay.example");
relay.current();
relay.changed().await;

fava.relays();
fava.destinations_for(query);
```

Reading relay state never creates a connection. Connections exist because a subscription or publication currently needs them.

## Does not own

- event validity or replacement;
- query results;
- publication completion;
- account session state;
- the app's authentication decision;
- routing or protocol-specific relay meaning.
