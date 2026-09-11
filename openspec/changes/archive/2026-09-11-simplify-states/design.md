## Context

See proposal.md for why. This change applies after `streaming-subscriptions`, where `relay.send` settles only on the relay's `OK` with its message and Publications already sends through the pool, recording `Accepted` or `Refused`.

- `SigningRequestPhase` and `SigningRequestEnd` (`crates/fava-accounts/src/lib.rs:163-176`) are copied into `MaterializationState` (`crates/fava-publications/src/lib.rs:608`, `:2034-2046`).
- `DeliveryState` is `Waiting | Accepted | Refused | Stopped` with no message (`crates/fava-publications/src/lib.rs:631-636`).
- `PublicationsCondition` is at `crates/fava-publications/src/lib.rs:861`.

## Goals / Non-Goals

**Goals:** one small public state per concept; the relay's message kept on every settled delivery.

**Non-Goals:** keeping old stored publications readable.

## Decisions

### 1. Signing requests

`SigningRequest` gives `Option<Result<Event, SignError>>`. The unsigned event and the wait for a signer stay private. A request released or shut down before it finishes closes with `None`; a result that arrives after the release is ignored.

### 2. Publications

- **Public state:** `PublicationState` exposes `event()`, `error()` and `deliveries()`. `error()` is a `PublicationError`: `Signing(String)` with the signer's message, or `Event(String)` when Events refused or could not store the event. It is stored as messages so it survives a restart.
- **Private record:** the unsigned input and the signed candidate stay private, so a restart resumes signing.
- **`DeliveryState`** becomes `Waiting | Accepted { message: String } | Refused { message: String }`. The message is a `String` because NIP-01 always sends one, possibly empty.
- **Stored format:** the delivery now carries its message, and the format changes without migration.
- **`PublicationsCondition` is removed.** A store failure still stops the owner internally, and every call after it returns the existing `PublishError` or `ProgressError`.

## Risks / Trade-offs

- [Old stored publications fail to decode.] → Accepted: there is no stored data to keep.

## Migration Plan

1. Accounts.
2. Publications and the redb store.
3. `fava`, examples, docs.

Rollback is reverting the change.
