# Mosaico MVP

Mosaico can use Fava for one unauthenticated NIP-29 relay, several local signing keys, durable local-first publication and reactive current state without owning Nostr lifecycle.

## Product profile

The MVP deliberately supports:

- exactly one app-configured relay for every Mosaico read and publication, including profiles;
- explicit `From([relay])`, `OnlyFrom([relay])` and `to([relay])` scope, with no assembled Router;
- several attached local signers keyed by public key;
- the current account plus `with_account(public_key)` for an exact operation;
- Fava-owned direct signing for BUD-11 and Fava-owned Publication signing;
- durable Publications backed by `PublicationStore` and volatile Events backed by `MemoryEventStore`;
- synchronous reactive subscriptions with complete current snapshots and wake-only change signals;
- pure NIP-29 queries, projections, decoders and management builders;
- the always-decline authentication policy.

The MVP does not include multi-relay routing, outbox discovery, an indexer relay, NIP-42 authentication, durable learned Events, saved-group writes, portable edits, remote signers or foreign-language bindings. These exclusions remove machinery; they do not create alternate APIs.

An unsolicited relay challenge becomes current and is declined without proving that any work is blocked. When the relay requires authentication for an exact `REQ` or `EVENT`, no `AUTH` frame is sent and that wire work ends with `AuthenticationEnd::Declined { challenge }`; the Subscription or Publication remains inspectable and is not renamed as empty, rejected or failed.

## Required app shape

Opening a Subscription is synchronous:

```rust
// Illustrative only.
let subscription = fava.subscribe(query.from([relay]));
render(subscription.current());
loop {
    subscription.changed().await;
    render(subscription.current());
}
```

The app never periodically rereads a handle. `changed()` wakes it; `current()` supplies the complete latest level, including result, exact sources and replay progress.

Publication acceptance is local and durable:

```rust
// Illustrative only.
let publication = fava
    .with_account(alice)
    .to([relay])
    .publish(builder)
    .await?;
```

Returning success means Publications durably recorded the stable publication id, author, authored body and exact destination. It does not mean signing or relay delivery completed. The event id appears only after signing. Mosaico may await changes and derive whether every current exact delivery is terminal; it may not treat that current condition as aggregate Publication finality.

Direct signing uses the same account selection and Signer boundary without creating a Publication, accepted Event or relay work:

```rust
// Illustrative only.
let authorization = fava
    .with_account(alice)
    .sign(bud11_authorization)
    .await?;
```

There is one signing primitive. Publications and NIP-42 may invoke that same account boundary internally; direct signing is its app-facing use when the signed event is not a publication.

NIP-29 group identity remains `(group id, relay)` even in a one-relay product. Group content uses `From(host)`. Relay-authored kinds `39000`–`39005` use `OnlyFrom(host)` and qualify the author against the host's current NIP-11 `self` key as defined in [NIP-29 simple groups](nip29.md).

## Delivery sequence

### 1. Core values and owner contracts

Implement stable ids, `ReadRelays`, event selections, account selection, direct signing, owner revisions, current-state handles and wake-only signals. Define Publication signing and relay-and-event-qualified delivery values without an aggregate finished state.

### 2. Accounts, Events and Subscriptions

Implement exact-public-key local signer attachment and current-account changes. Define the required `EventStore` boundary and provide `MemoryEventStore` for the MVP; no Events owner can be assembled without a store. Implement the single Events acceptance door, relay occurrences, replacement/deletion/expiry rules, minimum Events indexes and revisioned snapshots over that store.

Implement the closed reactive query graph required by Mosaico: current-account roots, tolerant extraction, compatible set operations, correlated selection families, relay-author qualification, contribution retraction and typed projection. This is MVP work, not a later extension.

### 3. Durable Publications

Define the `PublicationStore` contract at the Publications boundary and provide a redb-backed implementation for Mosaico. Keep an in-memory implementation for owner tests only.

Implement atomic acceptance, pending local projections, signer waiting, ordered Events acceptance, exact destinations and event-qualified delivery outcomes. Recovery replays the same owner transitions and resends the same immutable event id when its prior relay answer was not durably recorded.

### 4. One relay

Implement semantic read and send demand over the configured relay with `REQ`, `EVENT`, `EOSE`, `CLOSE` and `OK`. Relays may create as many physical Connections as current account isolation and wire state require; the product limit is one relay URL, not one socket.

Connection replacement uses another `ConnectionId`; stale results settle nothing. Reconnection and backoff follow current demand without polling. The omitted authentication policy always declines challenges.

### 5. NIP-29

Implement the pure `fava-simple-groups` package described in [NIP-29 simple groups](nip29.md): correlated group identity, group-content and relay-authored-state queries, relay-document qualification, current kinds `39000`–`39005`, and management builders. Saved-group reads are included; durable kind `10009` edits are not.

### 6. Mosaico adoption

Replace Mosaico's direct Nostr ownership with the Fava surface. Use the one configured relay for profiles and groups, replace observation bridges with Subscription handles, keep product-specific profile/status/chat/reaction decoding in Mosaico, and route every signature through the selected Fava account.

## User-shaped proof

The actual Mosaico binary is the final acceptance boundary against one fresh unauthenticated NIP-29 relay. Owner and package tests remain required for internal facts that no product command exposes; no acceptance-only Mosaico API is added merely to inspect them.

1. two attached session keys publish concurrently; independent relay inspection shows the exact selected author on each event;
2. group creation, membership change, profile, status, chat and reaction updates appear through live Subscription snapshots without consulting Mosaico's prior event database;
3. a management command produces a relay response visible in the exact `DestinationState` and event-qualified delivery;
4. a second isolated Mosaico process discovers a group and observes one remote chat solely through the relay; after that process and relay stop, the process restarts with the same home while the relay remains unavailable and the previously observed chat is absent; restoring the relay makes it reappear only after the wire capture shows the matching `REQ` and relay `EVENT`, proving the new `MemoryEventStore` began empty;
5. after durable publication acceptance, stopping the relay and process, restarting both, and restoring connectivity delivers the same event id and yields one current query match;
6. a strict wire fixture refuses one exact read and write as authentication-required; both end as `AuthenticationEnd::Declined { challenge }`, and no `AUTH` frame is sent;
7. BUD-11 direct signing verifies under the selected account while the durable Publication store and captured relay frames remain unchanged; an Accounts/Events owner test separately proves that direct signing creates no accepted Event;
8. interrupting and recreating the configured relay while the daemon remains running preserves semantic demand, and a later remote chat reaches the same running Mosaico process without reopening an app-defined subscription;
9. a kind `39000` event whose author differs from the current NIP-11 `self` key does not become authoritative group state; after that relay restarts with the event author as its `self` key, the same running Mosaico process admits the stored event without reopening its product reader. A package test separately proves that the unqualified raw event was retained.

## Later milestones

### Durable reading

Replace `MemoryEventStore` with one concrete durable EventStore and persist account session payloads independently from Publications. Prove offline restart with immediately available current query state and later signer reattachment.

### More query operations

Add only measured closed structural operations beyond the MVP graph. Preserve complete correlated values and one app-owned Subscription lifecycle.

### Routing and several relays

Assemble Routing, app/outbox/hint/fallback Routers, `ReadRelays::Routed`, destination reasons and source discovery. Prove that explicit selections and publications still bypass every Router.

### Authentication

Enable the existing NIP-42 policy and Connection-qualified state machine. Prove Alice/Bob Connection isolation, stale-result rejection and exact read/send resumption after accepted authentication.

### More signers and platforms

Add remote/browser signers, platform transports and foreign-language bindings only when a concrete product requires each boundary.
