## Why

Event ingress currently repeats the batch-level source on every event, hides `Events` behind relay- and subscription-specific traits, and gathers unrelated relay dependencies and mutable state in `RelayContext`. Publication state repeats its relay key and immutable event id, and persists `Waiting` although waiting is the absence of a relay answer. These shapes add work and authorities without representing independent facts.

## What Changes

- **BREAKING** Remove ingest `Delivery`. `Events` accepts a batch of typed events with one source carried once for the batch.
- Verify every event that may change retained state, source facts, or an app-visible result. Seen ephemeral events and stale replaceables may still be rejected before cryptography because they can change nothing.
- Give stores only explicitly verified events. `EventStore::save` receives the batch source once and returns final per-event `Retention::{Held, Dropped}` after the complete transaction; that result replaces the post-save presence loop and alone gates emission.
- **BREAKING** Make `EventStore` object-safe and erase it once inside a non-generic `Events`. Remove store generics from `Fava`, `Publications`, publication handles, and their callers. Relay and subscription code hold `Events` directly; relay `Cache`, proposed `EventAcceptor`, and subscription `Store` traits disappear.
- **BREAKING** Remove `RelayContext`. One stable `Relay` owns one URL, its NIP-11 document, connection state, and WebSocket protocol execution. Merely holding a `Relay` is no longer connection demand; an explicit connection or a live REQ/count/send/notice operation is. `RelayPool` remains in `fava-relay-pools` and owns only URL membership, one-`Relay`-per-URL reuse, and fleet shutdown; it creates relays without inspecting their dependencies.
- **BREAKING** Replace publication delivery records with original facts: a set of destination relay URLs and a map of relay URLs to the existing relay `Sent::{Accepted, Refused}` answer. Remove `AcquiredDestination`, publication `Delivery`, `DeliveryState`, duplicated relay/event-id fields, and persisted `Waiting`; a destination with no answer is waiting.
- Preserve source-filtered reads, relay demand, retry-until-answer behavior, NIP-11 behavior, publication restart behavior, and all event-cache rules.
- Preserve the current SQLite `json TEXT` representation and query behavior. Direct EVENT decoding is already owned by `direct-event-decode` and is not repeated here.
- Supersede the `Delivery`/`EventAcceptor` portions of `event-ingest-matching`. `relay-state-without-demand`, `stop-publishing`, `scoped-operations`, and `e2e-account-repl` must be reconciled with this change before they are applied; none may recreate `RelayContext`, store generics, or publication delivery records.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `event-ingest`: one batch-shaped acceptance path owns gating, verification, storage, and emission without a per-event delivery wrapper or alternate relay acceptor.
- `event-cache`: stores accept only verified events, receive shared batch facts once, and report final transactional retention through one object-safe store contract.
- `relay-access`: relay protocol execution, relay pooling, and app event ownership remain separate; no relay context or alternate event-cache door exists.
- `observable-states`: publications expose destinations and actual relay answers; waiting and repeated identity fields are derived rather than stored as delivery records.

## Impact

- Public API breaks across `fava-event-model`, `fava-event-store`, `fava-events`, `fava-relay`, `fava-relay-pools`, `fava-subscriptions`, `fava-publications`, and `fava`.
- Store operation failures become one `EventStoreError` preserving the underlying error as its source; store construction may retain backend-specific errors.
- `fava-publications`' retained codec changes. As with current publication-format changes, opening the old layout fails without modifying it; no migration or compatibility representation remains.
- Tests, examples, documentation, Cargo/Bazel dependency edges, active OpenSpec changes, and the retained ingest/multiplexing benchmarks require migration.
- No new dependency, storage engine, event-body format, polling loop, compatibility API, or second ingest path is introduced.
