## Why

Publications and signing requests expose their internal steps ("materialization", signing phases, an owner "condition") instead of what a caller acts on. A delivery also drops the relay's message and still has a `Stopped` state, although `relay.send` (from `streaming-subscriptions`) now settles only when the relay answers.

This change builds on `streaming-subscriptions`. The relay split, REQ/send/NIP-11 states, query results and subscriptions that this proposal used to cover moved there.

## What Changes

- **BREAKING** An Accounts signing request is `Option<Result<Event, SignError>>`: `None` while it waits for the signer or signs. Removed: `SigningRequestPhase`, `SigningRequestEnd`.
- **BREAKING** A publication exposes its signed event once it exists, an error if signing or the event failed, and one delivery per relay:
  - Each delivery is `Waiting`, `Accepted { message }` or `Refused { message }`, and the message is the relay's.
  - A delivery stays `Waiting` until its relay answers.
  - Removed: `MaterializationState`, `PublicationsCondition`, `DeliveryState::Stopped`.
  - The stored publication format changes with no migration; nothing stored needs to be kept.

## Capabilities

### New Capabilities

- `observable-states`: what callers see for signing requests and publications.

### Modified Capabilities

None: `openspec/specs/` holds no main specifications.

## Impact

- Crates: `fava-accounts`, `fava-publications`, `fava-publications-redb`, `fava`.
- Examples: `publish-as-account`, `publication-progress`.
- Docs: `docs/architecture/API.md`, `publications.md`, `accounts.md`.
