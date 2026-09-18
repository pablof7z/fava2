## Why

`remove-write-relays` made two shapes of publication legal that can never
reach a relay: one admitted with relay work disabled, and one admitted with no
explicit relay and routing off. Both are durably retained, signed, accepted
into Events, and reported as ordinary publications, yet no delivery exists or
can ever exist for them. An app that forgets a relay, or publishes through
`fava_simple_groups::scope([])`, gets a successful `Publication` that silently
goes nowhere. Fava has no local-only publication; a publish that has no path
to a relay is a caller error and must say so.

## What Changes

- **BREAKING** `Publications::publish` (and so `FavaHandle::publish` and
  `Fava::publish`, which project the resolved scope into `PublishOptions`)
  returns the new `PublishError::NoDeliveryPath { id: PublicationId }` when
  `relay_work` is false, or when `relay_work` is true, `on_relays` is empty,
  and `routing` is false.
- `publish` allocates the attempted `PublicationId` first, as it does today,
  and the check is the first admissibility check after that allocation. `id`
  names nothing retained. A refused call has no owner, store, signer, Event,
  Route, relay, or observer effect: it takes no transition lock, reads no owner
  condition, commits nothing, creates no `Publication`, signs nothing, accepts
  no Event into Events, projects no pending Event, wakes no observer, installs
  no Route, and creates no delivery. It takes precedence over `Closed`,
  `Failed`, `NoCurrentAccount`, and `NoSigner`, through the owner, a scoped
  handle, and ordinary `Fava::publish` after `Fava::apply`.
- Routed-empty stays valid: `relay_work` true, empty `on_relays`, `routing`
  true is admitted with no destination and acquires router-selected relays.
- **BREAKING** Retained state holds no unrouted publication without a
  destination. A persisted record in that shape fails to decode with a
  `StoreFailure`, like any other invalid persisted value.
- `fava_simple_groups::scope` over zero groups still returns an empty `Scope`
  (empty `on_relays`, routing false). Publishing under it returns
  `NoDeliveryPath`; the helper adds no relay and does not enable routing.
- Reverse the parts of archived `remove-write-relays` that made those shapes
  valid: its spec sentences and scenarios, the tests that assert admission of
  relay-disabled and empty-unrouted publications, the example and docs that
  describe them as valid. Every test that used an empty unrouted set only as
  a convenient "no delivery" fixture moves to a real delivery path.
- No second door, no option to opt into local-only publication, no fallback
  relay, no coercion of the caller's relay work.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `scoped-fava-defaults`: publication destinations stop admitting the two
  path-less shapes; a new requirement makes `publish` refuse them before
  admission with `PublishError::NoDeliveryPath` and no Publication or
  owner/store/signer/Event/route/relay/observer effect after the attempted id
  is allocated; the protocol-helper empty-group scenario changes from
  "creates no destination" to "refused"; "Source configuration resolves
  predictably" splits relay-disabled behavior exactly: a read creates no REQ
  demand, a publish is refused. Its
  current "neither REQ demand nor publication delivery" sentence and "Relay
  work is disabled" scenario read as an admitted no-op publish.

## Impact

- `fava-publications`: `PublishError` gains `NoDeliveryPath`, with `Display`
  and `source()` arms; `Publications::publish` gains the gate and loses its
  relay-disabled admission branch; `decode_store_state` rejects an unrouted
  record with no destination; in-crate tests, integration tests, README.
- `fava`: no production code change beyond what `Publications` does; its
  in-crate scoped-publication tests, `crates/fava/tests/scoped_api.rs`,
  `crates/fava/tests/shutdown_release.rs`, and README.
- `fava-publications-redb` in-crate tests, `fava-subscriptions` tests
  (`local_only()` fixture), `fava-simple-groups` (`scope` doc comment,
  package test, README), `examples/e2e/publication-progress` (the "empty fixed
  destination set" scenario and its README),
  `spikes/api-performance/tests/pending_matching.rs` only if it breaks (it
  already publishes routed).
- `docs/architecture/{publications,routing,API,nip29}.md`; the stale
  "valid and performs no delivery" claim in `crates/fava/README.md`.
- `filtered-publication-events` (active) deletes `Publications::unsigned`,
  which this change's refusal test reads. Whichever lands second adapts the
  test to the pending-publication door that exists then (task 6.3).
- Persisted publication stores holding a relay-disabled or empty-unrouted
  publication written by an earlier build no longer load and must be
  recreated.
- Non-goals: routing algorithms, Scope resolution and validation, subscription
  relay work, `exclusive_relays`, terminality rules, `all_destinations_accepted`
  (its defensive non-empty guard and doc comment stay), and the
  `fava_simple_groups::scope` signature all stay as they are.
