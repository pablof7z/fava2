## Why

Fava models one app-visible event level as accepted events plus a conditional
unsigned-publication overlay, then gives query, count, watch and subscribe
separate paths through those pieces. The distinction creates
`pending_projection`, duplicate unsigned types, `Match` variants, merge rules
and lifecycle exceptions for a fact that is unconditional: every admitted
publication is locally observable.

## What Changes

- Every admitted publication enters one public event level immediately and
  remains there while the publication is retained, whether it is awaiting a
  signer, signed, accepted, failed or stopped.
- A builder is fixed to its author, `created_at` and final event id on admission
  and is represented by an `Event` with an all-zero signature until signing
  supplies the real signature. An all-zero input Event follows the same signer
  path; `EventInput::Signed` becomes `EventInput::Event`. Signing updates that
  same event-id entry.
- Query reads that level, count counts it, watch follows a public `Request`
  without relay work, and subscribe follows that Request while adding relay
  demand. All four use the same reduction over
  filters, source admission, Nostr visibility rules and ordering; count removes
  limits before that reduction, as its existing contract requires.
- **BREAKING** Public results use `EventRecord` directly. Delete `Match`,
  `Match::Signed`, `Match::Unsigned`, their origin checks and their duplicated
  event-field accessors.
- **BREAKING** Delete `pending_projection`, `unsigned_of`, both public
  `Unsigned` maps, `Subscriptions::with_unsigned`, and every pending-only read,
  wake, matching path, identity term and persisted field. Do not leave aliases
  or compatibility doors.
- **BREAKING** Replace `AcceptedEventReference` with `EventTarget` for ordinary
  replies and tags, and require a verified `RepostTarget` only where repost
  content embeds the complete Event. A queued local Event remains referenceable
  but an all-zero or invalid Event never enters wire EVENT content.
- Treat every queued publication as `Source::Local`; signing, acceptance and
  delivery progress never decide whether it belongs to the level. Verification
  still gates accepted-event storage and relay-originated events, not the
  caller's already-admitted local publication.
- Apply replacement, addressable, deletion, expiry, deduplication and filter
  rules once across the complete level. Internally watch the accepted
  coordinate winner and applicable deletion Events for every retained
  publication, so caller filters cannot resurrect local history. For an equal
  claimed id, the verified accepted-owner Event wins over a publication copy;
  otherwise no rule branches on queued versus accepted origin.
- Supersede `filtered-publication-events`, `event-match-payload`,
  `unified-fava-event-observation` and `relayless-subscription-opening`; they
  must be removed rather than landed.
  Reconcile and land `stop-publishing` first so stopping ends work without
  hiding its retained publication. Reconcile `event-ingest-matching` vocabulary
  and identity with the one level, and rebase
  `subscription-demand-composition`'s complete current-results requirement
  without changing its relay-demand decisions.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `event-subscriptions`: query, count, watch and subscribe read one event level;
  every retained publication participates through one `EventRecord` shape.
- `observable-states`: a publication exposes its event from admission, with the
  signature changing in place when signing succeeds; failure and stop do not
  hide it.
- `event-ingest`: signature verification continues to gate accepted ingestion,
  storage and relay provenance without gating trusted publishing-queue
  visibility.
- `scoped-fava-defaults`: all four observation operations apply resolved source
  admission to the same level, and a refused publication creates no level
  entry or wake.

## Impact

- `fava-publications`: delete the pending-projection bit and wire field, unsigned
  collection, derived rebuild and observation plumbing; expose retained queued
  events without a second lifecycle.
- `fava-subscriptions`: delete unsigned state, `Match`, dual-source evaluation
  and `with_unsigned`; consume the one level for current results and changes.
- `fava-events`, `fava-event-model` and `fava`: make `EventRecord` the one result
  payload and make query, count, watch and subscribe agree without weakening
  the verified store boundary.
- Protocol crates, routers, examples, benchmarks and documentation migrate from
  `Match` and accepted-only facade reads to the one event level.
- Publication-store wire compatibility breaks because `pending_projection` is
  removed; pre-release stores using the old record shape must be recreated.
- The four superseded active change directories are deleted. No compatibility
  alias, second accessor, pending-only signal or accepted-only public facade
  remains.
